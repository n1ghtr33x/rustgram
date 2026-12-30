//! A file that plays while it is still coming: a byte stream for Media
//! Foundation that waits for the parts of the file (media/streaming of
//! Telegram Desktop). The waiting is on a thread of its own, and it ends as
//! soon as whoever plays the file is gone.

use anyhow::{Result, anyhow, ensure};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use futures::executor::block_on;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU32, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use tdlib_rs::{enums, functions};
use windows::{
    Win32::{Foundation::*, Media::MediaFoundation::*},
    core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, implement},
};

/// Loader::kPartSize
const PART: u64 = 128 << 10;
/// How many parts are kept: the sound and the pictures may lie far apart.
const KEPT: usize = 64;
/// How often it is looked whether a part has come
const LOOK: Duration = Duration::from_millis(40);
/// After so long without a part it is asked for again
const AGAIN: Duration = Duration::from_secs(5);
/// kLoadInAdvanceForRemote: so many seconds of the film are asked for at once
const AHEAD: u64 = 32;
/// What plays comes before every other download.
const PRIORITY: i32 = 32;
/// What an asynchronous read says about how much it has read
const COUNT: GUID = GUID::from_u128(0x5b0b0d4a_61c6_4a57_9c0c_5f0f8a3c2f11);

/// A part of the file from a place on, if all of it is here, and up to where
/// the file is here from that place on. An empty part only asks for the latter.
pub type Fetch = Box<dyn FnMut(u64, usize) -> Result<(Option<Vec<u8>>, u64)> + Send>;

/// What the player and the stream that it reads know of each other.
#[derive(Default)]
pub struct Link {
    /// The player is gone: nothing waits any longer, nor writes into its memory.
    closed: Mutex<bool>,
    /// How many times in a row a part was looked for in vain
    missed: AtomicU32,
    size: AtomicU64,
    /// Up to where the file is here, from the place that was read last
    reach: AtomicU64,
}

impl Link {
    fn gate(&self) -> MutexGuard<'_, bool> {
        self.closed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn close(&self) {
        *self.gate() = true;
    }

    /// Whether the player waits for a part that is not here yet, and has
    /// done so for a moment
    pub fn waits(&self) -> bool {
        self.missed.load(Ordering::Relaxed) > 4
    }

    /// Up to where the file is here, as a part of the whole (receivedTill).
    pub fn reach(&self) -> f32 {
        let size = self.size.load(Ordering::Relaxed);
        if size == 0 { 0. } else { self.reach.load(Ordering::Relaxed) as f32 / size as f32 }
    }
}

/// Tells how large the file is and how to get its parts. It may wait too.
type Begin = Box<dyn FnOnce() -> Result<(u64, Fetch)> + Send>;

/// The film is on its way.
pub struct Remote {
    begin: Begin,
    pub link: Arc<Link>,
}

impl Remote {
    fn new(begin: impl FnOnce() -> Result<(u64, Fetch)> + Send + 'static) -> Self {
        Self { begin: Box::new(begin), link: Arc::default() }
    }

    /// A file of Telegram that lasts so many seconds.
    pub fn telegram(client: i32, file: i32, seconds: i32) -> Self {
        Self::new(move || {
            let enums::File::File(found) = block_on(functions::get_file(file, client)).map_err(failed)?;
            let size = found.size.max(0) as u64;
            ensure!(size > 0, "nobody knows how large file {file} is");
            let ahead = (size / seconds.max(1) as u64 * AHEAD).clamp(8 * PART, 512 * PART);
            let mut load = Load::new(client, file);
            Ok((size, Box::new(move |at, count| block_on(load.part(at, count, ahead, size)))))
        })
    }

    /// The made-up chats have a film that comes in ten seconds. All of it is
    /// one part, so only the line of what is here moves.
    pub fn demo() -> Self {
        Self::new(|| {
            let film = std::fs::read(crate::telegram::td::root().join("assets/demo/video.mp4"))?;
            let (size, since) = (film.len() as u64, Instant::now());
            let fetch = move |at: u64, count: usize| {
                let share = since.elapsed().as_secs_f64() / 10.;
                let here = film.get(at as usize..at as usize + count).filter(|_| share > 0.3);
                Ok((here.map(<[u8]>::to_vec), (size as f64 * share.min(1.)) as u64))
            };
            Ok((size, Box::new(fetch)))
        })
    }
}

fn failed(error: tdlib_rs::types::Error) -> anyhow::Error {
    anyhow!("{} {}", error.code, error.message)
}

/// How many streams read a file of a client, and whether TDLib was asked for it
static READ: Mutex<BTreeMap<(i32, i32), (usize, bool)>> = Mutex::new(BTreeMap::new());

/// The downloading of a file for a stream. It ends together with the last
/// stream of this file: a film that begins to sound has another one.
struct Load {
    client: i32,
    file: i32,
    /// From where, up to where and when TDLib was asked last
    asked: Option<(u64, u64, Instant)>,
}

impl Load {
    fn new(client: i32, file: i32) -> Self {
        READ.lock().unwrap_or_else(PoisonError::into_inner).entry((client, file)).or_default().0 += 1;
        Self { client, file, asked: None }
    }

    /// One stream less. Returns whether the downloading has to end: nobody else
    /// reads the file, and one of its streams has asked for it.
    fn leave(&self) -> bool {
        let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (self.client, self.file);
        let Some((count, asked)) = read.get_mut(&key) else { return false };
        *count -= 1;
        *asked |= self.asked.is_some();
        let ends = *count == 0 && *asked;
        if *count == 0 {
            read.remove(&key);
        }
        ends
    }

    async fn part(&mut self, at: u64, count: usize, ahead: u64, size: u64) -> Result<(Option<Vec<u8>>, u64)> {
        let (client, file) = (self.client, self.file);
        let prefix = functions::get_file_downloaded_prefix_size(file, at as i64, client).await;
        let enums::FileDownloadedPrefixSize::FileDownloadedPrefixSize(prefix) = prefix.map_err(failed)?;
        let reach = at + prefix.size.max(0) as u64;
        let here = reach >= at + count as u64;
        if count > 0 && reach < size && asks(self.asked, at, here, ahead, size, Instant::now()) {
            self.asked = Some((at, at + ahead, Instant::now()));
            functions::download_file(file, PRIORITY, at as i64, ahead as i64, false, client).await.map_err(failed)?;
        }
        if !here || count == 0 {
            return Ok((None, reach));
        }
        let data = functions::read_file_part(file, at as i64, count as i64, client).await;
        let enums::Data::Data(data) = data.map_err(failed)?;
        Ok((Some(BASE64_STANDARD.decode(data.data)?), reach))
    }
}

/// Whether TDLib has to be asked for what comes from `at` on: another place is
/// read now, half of what was asked for has been read, or it does not come.
fn asks(asked: Option<(u64, u64, Instant)>, at: u64, here: bool, ahead: u64, size: u64, now: Instant) -> bool {
    let Some((from, to, when)) = asked else { return true };
    let late = !here && now.duration_since(when) > AGAIN;
    !(from..to).contains(&at) || (to < size && at + ahead / 2 > to) || late
}

impl Drop for Load {
    fn drop(&mut self) {
        // The list of downloads goes on by itself: TDLib keeps the two apart.
        if self.leave() {
            let _ = block_on(functions::cancel_download_file(self.file, false, self.client));
        }
    }
}

/// Somebody wants so many bytes from a place on.
struct Ask {
    at: u64,
    count: usize,
    to: Answer,
}

enum Answer {
    /// Somebody waits for them.
    Now(Sender<Vec<u8>>),
    /// They are written into its memory, and then the caller is told.
    Later(Target),
}

struct Target {
    memory: *mut u8,
    result: IMFAsyncResult,
}

// SAFETY: the memory belongs to the read until it is over, and the results of
// Media Foundation may be used on every thread.
unsafe impl Send for Target {}

/// Reads the parts for the stream, and keeps those that were read last.
struct Parts {
    size: u64,
    fetch: Fetch,
    link: Arc<Link>,
    /// The last one was read last.
    kept: VecDeque<(u64, Vec<u8>)>,
}

impl Parts {
    fn serve(mut self, asks: Receiver<Ask>) {
        let mut last = 0;
        loop {
            let ask = match asks.recv_timeout(Duration::from_millis(500)) {
                Ok(ask) => ask,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // The rest goes on coming while the film stands.
                    if self.link.reach() < 1.
                        && !*self.link.gate()
                        && let Ok((_, reach)) = (self.fetch)(last, 0)
                    {
                        self.link.reach.store(reach, Ordering::Relaxed);
                    }
                    continue;
                }
            };
            last = ask.at / PART * PART;
            let read = self.read(ask.at, ask.count);
            self.link.missed.store(0, Ordering::Relaxed);
            if let Err(error) = &read
                && !*self.link.gate()
            {
                eprintln!("stream: {error:#}");
            }
            match ask.to {
                // Without an answer the one who waits sees that it failed.
                Answer::Now(answer) => drop(read.map(|data| answer.send(data))),
                Answer::Later(Target { memory, result }) => {
                    let gate = self.link.gate();
                    // SAFETY: the memory is as large as was asked for, and it is
                    // there until the stream is closed or the read is over.
                    unsafe {
                        let status = match read.ok().filter(|_| !*gate) {
                            Some(data) => {
                                std::ptr::copy_nonoverlapping(data.as_ptr(), memory, data.len());
                                let count = result.GetObject().and_then(|count| count.cast::<IMFAttributes>());
                                count.and_then(|count| count.SetUINT32(&COUNT, data.len() as u32))
                            }
                            None => Err(E_ABORT.into()),
                        };
                        let _ = result.SetStatus(HRESULT::from(status));
                        drop(gate);
                        let _ = MFInvokeCallback(&result);
                    }
                }
            }
        }
    }

    fn read(&mut self, at: u64, count: usize) -> Result<Vec<u8>> {
        let end = (at + count as u64).min(self.size);
        let mut data = Vec::with_capacity(count);
        while at + (data.len() as u64) < end {
            let from = at + data.len() as u64;
            let start = from / PART * PART;
            let part = self.part(start)?;
            let part = &part[(from - start) as usize..];
            data.extend(&part[..part.len().min((end - from) as usize)]);
        }
        Ok(data)
    }

    fn part(&mut self, start: u64) -> Result<&[u8]> {
        if let Some(at) = self.kept.iter().position(|(kept, _)| *kept == start) {
            let part = self.kept.remove(at).unwrap();
            self.kept.push_back(part);
        } else {
            let count = PART.min(self.size - start) as usize;
            let part = loop {
                ensure!(!*self.link.gate(), "nobody reads any more");
                let (part, reach) = (self.fetch)(start, count)?;
                self.link.reach.store(reach, Ordering::Relaxed);
                match part {
                    Some(part) => break part,
                    None => {
                        self.link.missed.fetch_add(1, Ordering::Relaxed);
                        thread::sleep(LOOK);
                    }
                }
            };
            ensure!(part.len() == count, "a part of {} bytes instead of {count}", part.len());
            self.kept.push_back((start, part));
            if self.kept.len() > KEPT {
                self.kept.pop_front();
            }
        }
        Ok(&self.kept.back().unwrap().1)
    }
}

#[implement(IMFByteStream)]
struct Stream {
    size: u64,
    at: Mutex<u64>,
    asks: Sender<Ask>,
    link: Arc<Link>,
}

/// The stream of a film that is on its way.
pub fn open(remote: Remote) -> Result<IMFByteStream> {
    let Remote { begin, link } = remote;
    let (size, fetch) = begin()?;
    link.size.store(size, Ordering::Relaxed);
    let (asks, inbox) = channel();
    let parts = Parts { size, fetch, link: link.clone(), kept: VecDeque::new() };
    thread::spawn(move || parts.serve(inbox));
    Ok(Stream { size, at: Mutex::new(0), asks, link }.into())
}

impl Stream {
    fn place(&self) -> MutexGuard<'_, u64> {
        self.at.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The place to read from; what is read next comes after that.
    fn take(&self, count: u32) -> u64 {
        let mut place = self.place();
        let at = *place;
        *place = (at + count as u64).min(self.size.max(at));
        at
    }

    fn ask(&self, ask: Ask) -> windows::core::Result<()> {
        if *self.link.gate() {
            return Err(E_ABORT.into());
        }
        self.asks.send(ask).map_err(|_| E_ABORT.into())
    }
}

impl IMFByteStream_Impl for Stream_Impl {
    fn GetCapabilities(&self) -> windows::core::Result<u32> {
        Ok(MFBYTESTREAM_IS_READABLE | MFBYTESTREAM_IS_SEEKABLE)
    }

    fn GetLength(&self) -> windows::core::Result<u64> {
        Ok(self.size)
    }

    fn SetLength(&self, _: u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetCurrentPosition(&self) -> windows::core::Result<u64> {
        Ok(*self.place())
    }

    fn SetCurrentPosition(&self, position: u64) -> windows::core::Result<()> {
        *self.place() = position;
        Ok(())
    }

    fn IsEndOfStream(&self) -> windows::core::Result<BOOL> {
        Ok((*self.place() >= self.size).into())
    }

    fn Read(&self, into: *mut u8, count: u32, read: *mut u32) -> windows::core::Result<()> {
        let (answer, waits) = channel();
        self.ask(Ask { at: self.take(count), count: count as usize, to: Answer::Now(answer) })?;
        let data = waits.recv().map_err(|_| windows::core::Error::from(E_ABORT))?;
        // SAFETY: the caller has memory for as much as it has asked for.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), into, data.len());
            if !read.is_null() {
                *read = data.len() as u32;
            }
        }
        Ok(())
    }

    fn BeginRead(
        &self,
        into: *mut u8,
        count: u32,
        callback: Ref<IMFAsyncCallback>,
        state: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        // SAFETY: COM calls with valid arguments.
        let result = unsafe {
            let mut read = None;
            MFCreateAttributes(&mut read, 1)?;
            let read = read.map(IUnknown::from);
            MFCreateAsyncResult(read.as_ref(), callback.as_ref(), state.as_ref())?
        };
        self.ask(Ask { at: self.take(count), count: count as usize, to: Answer::Later(Target { memory: into, result }) })
    }

    fn EndRead(&self, result: Ref<IMFAsyncResult>) -> windows::core::Result<u32> {
        let result = result.ok()?;
        // SAFETY: COM calls on what `BeginRead` has made.
        unsafe {
            result.GetStatus()?;
            result.GetObject()?.cast::<IMFAttributes>()?.GetUINT32(&COUNT)
        }
    }

    fn Write(&self, _: *const u8, _: u32) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn BeginWrite(
        &self,
        _: *const u8,
        _: u32,
        _: Ref<IMFAsyncCallback>,
        _: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EndWrite(&self, _: Ref<IMFAsyncResult>) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn Seek(&self, origin: MFBYTESTREAM_SEEK_ORIGIN, by: i64, _: u32) -> windows::core::Result<u64> {
        let mut place = self.place();
        let from = if origin == msoCurrent { *place } else { 0 };
        *place = from.saturating_add_signed(by);
        Ok(*place)
    }

    fn Flush(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn Close(&self) -> windows::core::Result<()> {
        self.link.close();
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::media::{
        player::{Player, Source, Track},
        video,
    };
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn the_last_stream_ends_the_download() {
        // No client has this number.
        let mut loads = [(); 3].map(|_| Load::new(-7, 1));
        loads[0].asked = Some((0, 1, Instant::now()));
        let ends = loads.each_ref().map(Load::leave);
        // Dropping them would leave once more.
        loads.into_iter().for_each(std::mem::forget);
        assert_eq!(ends, [false, false, true]);
        let quiet = Load::new(-7, 1);
        assert!(!quiet.leave(), "nothing was asked for");
        std::mem::forget(quiet);
    }

    /// A film of 20 seconds that is several parts long. Its index is where
    /// Windows puts it, after the pictures, unless it is moved.
    fn film(name: &str, index_first: bool) -> Vec<u8> {
        let path = std::env::temp_dir().join(format!("rustgram-{name}-{}.mp4", std::process::id()));
        // Noise, which cannot be made small
        let color = |n: u32, x: u32, y: u32| {
            let mix = (n * 7919 + x / 4 * 104729 + y / 4 * 1299709).wrapping_mul(2654435761);
            [(mix >> 24) as u8, (mix >> 16) as u8, 200]
        };
        video::write_film(&path, 320, 240, 20, color);
        if index_first {
            video::index_first(&path).unwrap();
        }
        let data = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(data.len() as u64 > 6 * PART, "{} bytes", data.len());
        data
    }

    /// The film as if it came slowly: only the parts named by `here` are there.
    fn slow(data: Vec<u8>, here: impl Fn(u64) -> bool + Send + 'static) -> Remote {
        let size = data.len() as u64;
        let fetch = move |at: u64, count: usize| {
            let ready = |at: &u64| here(at / PART);
            let reach = (at..size).step_by(PART as usize).take_while(ready).last().map_or(at, |at| at + PART);
            let part = here(at / PART).then(|| data[at as usize..][..count].to_vec());
            Ok((part, reach.min(size)))
        };
        Remote::new(move || Ok((size, Box::new(fetch))))
    }

    fn wait(player: &mut Player, what: &str, done: impl Fn(&Player) -> bool) {
        let start = Instant::now();
        while !done(player) {
            player.poll();
            assert!(!player.state.failed && start.elapsed() < Duration::from_secs(15), "{what}: {:?}", player.state);
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_film_plays_before_all_of_it_is_here() {
        let data = film("stream", true);
        let parts = (data.len() as u64).div_ceil(PART);
        // At first only the beginning is here, then all of it.
        let here = Arc::new(AtomicU64::new(parts / 3));
        let farthest = Arc::new(AtomicU64::new(0));
        let remote = slow(data, {
            let (here, farthest) = (here.clone(), farthest.clone());
            move |part| {
                farthest.fetch_max(part, Ordering::Relaxed);
                part < here.load(Ordering::Relaxed)
            }
        });
        let link = remote.link.clone();
        let mut player = Player::start(Track::default(), Source::Remote(remote));
        player.resize((160., 120.));
        wait(&mut player, "the beginning", |p| p.shown.is_some() && p.state.position > 0.5);
        assert!((player.state.duration - 20.).abs() < 0.5, "{}", player.state.duration);
        assert!(link.reach() < 0.6, "{}", link.reach());
        // What is not here is waited for, and plays once it has come. What
        // the engine is reading comes first, then the place that is wanted.
        player.seek(0.8);
        wait(&mut player, "a jump", |p| p.state.position > 15.9 && link.waits());
        here.store(parts / 3 + 2, Ordering::Relaxed);
        wait(&mut player, "waiting", |_| farthest.load(Ordering::Relaxed) > parts / 2 && link.waits());
        let before = player.state.position;
        thread::sleep(Duration::from_millis(300));
        player.poll();
        assert!(player.state.position - before < 0.2, "{before} {}", player.state.position);
        here.store(parts, Ordering::Relaxed);
        wait(&mut player, "the rest", |p| p.state.position > 16.3 && !p.state.paused);
        assert!(!link.waits());
        wait(&mut player, "the end", |_| link.reach() == 1.);
    }

    #[test]
    fn an_index_at_the_end_is_read_first() {
        let data = film("late-index", false);
        let parts = (data.len() as u64).div_ceil(PART);
        // The middle never comes.
        let remote = slow(data, move |part| part < parts / 3 || part >= parts - 1);
        let mut player = Player::start(Track::default(), Source::Remote(remote));
        player.resize((160., 120.));
        wait(&mut player, "the beginning", |p| p.shown.is_some() && p.state.position > 0.3);
    }

    #[test]
    fn a_player_that_is_gone_waits_for_nothing() {
        let data = film("gone", true);
        let looked = Arc::new(AtomicUsize::new(0));
        let remote = slow(data, {
            let looked = looked.clone();
            move |part| {
                looked.fetch_add(1, Ordering::Relaxed);
                part < 1
            }
        });
        let link = Arc::downgrade(&remote.link);
        let mut player = Player::start(Track::default(), Source::Remote(remote));
        wait(&mut player, "waiting", |_| link.upgrade().is_some_and(|link| link.waits()));
        drop(player);
        let start = Instant::now();
        // The stream, its thread and what it reads from are all let go.
        while link.strong_count() > 0 || Arc::strong_count(&looked) > 1 {
            assert!(start.elapsed() < Duration::from_secs(5), "{} left", link.strong_count());
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn tdlib_is_asked_ahead_and_not_twice() {
        let (now, size) = (Instant::now(), 100 * PART);
        let ask = |asked, at, here| asks(asked, at * PART, here, 16 * PART, size, now);
        assert!(ask(None, 0, true));
        let asked = Some((0, 16 * PART, now));
        assert!(!ask(asked, 3, true) && !ask(asked, 3, false));
        // Half of it has been read, or something else is wanted.
        assert!(ask(asked, 9, true) && ask(asked, 40, false));
        assert!(!ask(Some((84 * PART, size, now)), 95, true));
        let before = now.checked_sub(AGAIN + LOOK).unwrap();
        assert!(ask(Some((0, 16 * PART, before)), 3, false) && !ask(Some((0, 16 * PART, before)), 3, true));
    }
}
