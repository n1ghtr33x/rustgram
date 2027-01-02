//! Plays one video or voice message with sound, using Windows' media engine.
//!
//! The engine lives on a thread of its own. The window sends it commands and
//! picks up the newest frame whenever it is ready to draw.

use crate::{
    media::motion,
    media::stream::{self, Link, Remote},
    media::video,
    media::voice,
};
use anyhow::{Context as _, Result};
use gpui::RenderImage;
use image::RgbaImage;
use std::{
    any::Any,
    fs,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Imaging::*},
        Media::MediaFoundation::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::SHCreateMemStream,
    },
    core::{BSTR, HSTRING, Interface, implement},
};

/// Voice files above this are not read into memory.
const MAX_VOICE: u64 = 100 << 20;

#[derive(Clone, Copy, Debug)]
enum Command {
    Toggle,
    /// From the beginning once more
    Again,
    /// Seconds
    Seek(f64),
    /// The size of the picture on the screen
    Size(u32, u32),
    Mute(bool),
    /// From 0 to 1
    Volume(f64),
    /// How many times faster than usual
    Rate(f64),
    /// Quarter turns of the picture against the clock
    Turn(u8),
    /// One picture on, or back
    Step(bool),
    /// The picture that is shown, as large as the film itself
    Still,
}

#[derive(Clone, Default, Debug)]
pub struct State {
    pub position: f64,
    /// Zero until it is known.
    pub duration: f64,
    pub paused: bool,
    pub ended: bool,
    pub failed: bool,
    /// For a file that is still coming: up to which part of the whole it is
    /// here, and whether the player waits for more
    pub received: Option<f32>,
    pub waits: bool,
}

#[derive(Default)]
struct Shared {
    state: State,
    /// The newest frame that has not been picked up.
    frame: Option<Arc<RenderImage>>,
    /// A picture in the size of the film that was asked for
    still: Option<Arc<RenderImage>>,
}

/// What is being played.
#[derive(Clone, Debug, Default)]
pub struct Track {
    pub chat: i64,
    pub message: i64,
    /// Who sent it
    pub title: String,
    pub date: i64,
    /// An ordinary video, as opposed to a voice or round message
    pub film: bool,
    /// Music, which has its own order
    pub song: bool,
    /// How long it is said to be, before the file tells
    pub seconds: i32,
    /// The file that plays
    pub file: i32,
}

/// Where a film or sound is read from
pub enum Source {
    File(PathBuf),
    /// It is still coming.
    Remote(Remote),
}

impl From<PathBuf> for Source {
    fn from(path: PathBuf) -> Self {
        Self::File(path)
    }
}

pub struct Player {
    pub track: Track,
    /// The state and picture as of the last `poll`.
    pub state: State,
    pub shown: Option<Arc<RenderImage>>,
    /// The part of the whole that the pointer drags the playing to, until it
    /// lets go (startSeeking and finishSeeking)
    pub seeking: Option<f32>,
    /// What holds it for the pointer: it goes with the element that is dragged along
    holder: Option<Weak<dyn Any>>,
    /// The part where the pointer rests over the shape of a voice message
    pub hover: Option<f32>,
    size: (u32, u32),
    turns: u8,
    /// Dropping it stops the thread.
    commands: Sender<Command>,
    shared: Arc<Mutex<Shared>>,
    /// What is known of a file that is still coming
    pub link: Option<Arc<Link>>,
    /// Something of it was heard or seen.
    begun: bool,
}

impl Drop for Player {
    fn drop(&mut self) {
        // The engine may be waiting for a part that will not come.
        if let Some(link) = &self.link {
            link.close();
        }
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Player {
    pub fn start(track: Track, source: impl Into<Source>) -> Self {
        Self::begin(track, source.into(), false)
    }

    /// A film that is only seen, and begins anew at its end
    pub fn silent(track: Track, source: Source) -> Self {
        Self::begin(track, source, true)
    }

    fn begin(track: Track, source: Source, silent: bool) -> Self {
        let (commands, inbox) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let link = match &source {
            Source::Remote(remote) => Some(remote.link.clone()),
            Source::File(_) => None,
        };
        thread::spawn({
            let shared = shared.clone();
            move || {
                if let Err(error) = play(source, silent, &inbox, &shared) {
                    eprintln!("player: {error:#}");
                    lock(&shared).state.failed = true;
                }
            }
        });
        Self {
            track,
            state: State::default(),
            shown: None,
            seeking: None,
            holder: None,
            hover: None,
            size: (0, 0),
            turns: 0,
            commands,
            shared,
            link,
            begun: false,
        }
    }

    /// Whether it has begun since the last time this was asked: what cannot be
    /// played never does.
    pub fn begins(&mut self) -> bool {
        let goes = !self.state.failed && (self.state.position > 0. || self.shown.is_some());
        goes && !std::mem::replace(&mut self.begun, true)
    }

    pub fn plays(&self, chat: i64, message: i64) -> bool {
        self.track.chat == chat && self.track.message == message
    }

    pub fn mute(&self, muted: bool) {
        let _ = self.commands.send(Command::Mute(muted));
    }

    pub fn volume(&self, volume: f64) {
        let _ = self.commands.send(Command::Volume(volume.clamp(0., 1.)));
    }

    pub fn rate(&self, rate: f64) {
        let _ = self.commands.send(Command::Rate(rate));
    }

    /// Turns the picture by quarters against the clock.
    pub fn turn(&mut self, turns: u8) {
        if std::mem::replace(&mut self.turns, turns % 4) != turns % 4 {
            let _ = self.commands.send(Command::Turn(turns % 4));
            // The engine draws the picture as it lies in the file.
            self.size = (0, 0);
        }
    }

    /// Asks for the picture that is shown, as large as the film itself is;
    /// `take_still` has it a moment later.
    pub fn ask_still(&self) {
        let _ = self.commands.send(Command::Still);
    }

    pub fn take_still(&self) -> Option<Arc<RenderImage>> {
        lock(&self.shared).still.take()
    }

    /// Goes on by so many seconds, or back.
    pub fn skip(&self, seconds: f64) {
        if self.state.duration > 0. {
            let to = (self.state.position + seconds).clamp(0., self.state.duration);
            let _ = self.commands.send(Command::Seek(to));
        }
    }

    /// Shows the next picture of a film that stands, or the one before.
    pub fn step(&self, forward: bool) {
        let _ = self.commands.send(Command::Step(forward));
    }

    pub fn toggle(&self) {
        let _ = self.commands.send(Command::Toggle);
    }

    /// Plays from the beginning, whether it has ended or not.
    pub fn again(&self) {
        let _ = self.commands.send(Command::Again);
    }

    /// Goes to a part of the whole, from 0 to 1.
    pub fn seek(&self, part: f64) {
        if self.state.duration > 0. {
            let _ = self.commands.send(Command::Seek(part.clamp(0., 1.) * self.state.duration));
        }
    }

    /// The pointer drags the playing to a part; `held` is the state of the
    /// element that it drags along.
    pub fn drag<T: 'static>(&mut self, part: f32, held: &Rc<T>) {
        let held: Weak<dyn Any> = Rc::downgrade(held) as Weak<dyn Any>;
        (self.seeking, self.holder) = (Some(part), Some(held));
    }

    /// Ends a drag whose element is no longer drawn: nobody else would hear
    /// that the button is let go. Returns whether there was one.
    pub fn let_go(&mut self) -> bool {
        let lost = self.holder.as_ref().is_some_and(|held| held.strong_count() == 0);
        if lost {
            self.holder = None;
        }
        match self.seeking.take_if(|_| lost) {
            Some(part) => {
                self.seek(part as f64);
                true
            }
            None => false,
        }
    }

    /// Goes to a moment, as soon as the file is open.
    pub fn go_to(&self, seconds: f64) {
        let _ = self.commands.send(Command::Seek(seconds.max(0.)));
    }

    /// Tells how large the picture is drawn, in screen pixels.
    pub fn resize(&mut self, (w, h): (f32, f32)) {
        let side = |v: f32| (v.round() as u32).clamp(1, 4096);
        let (w, h) = if self.turns % 2 == 1 { (h, w) } else { (w, h) };
        let size = (side(w), side(h));
        if std::mem::replace(&mut self.size, size) != size {
            let _ = self.commands.send(Command::Size(size.0, size.1));
        }
    }

    /// The same for what has not been told of yet
    pub fn first_size(&mut self, size: (f32, f32)) {
        if self.size == (0, 0) {
            self.resize(size);
        }
    }

    /// The part that has been played, from 0 to 1, or the part that it is
    /// being dragged to.
    pub fn progress(&self) -> f32 {
        if let Some(part) = self.seeking {
            part
        } else if self.state.duration > 0. {
            (self.state.position / self.state.duration).clamp(0., 1.) as f32
        } else {
            0.
        }
    }

    /// Takes over the newest state and frame; returns the frame it replaced.
    pub fn poll(&mut self) -> Option<Arc<RenderImage>> {
        let mut shared = lock(&self.shared);
        self.state = shared.state.clone();
        self.state.received = self.link.as_ref().map(|link| link.reach());
        self.state.waits = self.link.as_ref().is_some_and(|link| link.waits());
        let frame = shared.frame.take()?;
        self.shown.replace(frame)
    }
}

#[implement(IMFMediaEngineNotify)]
struct Ignore;

impl IMFMediaEngineNotify_Impl for Ignore_Impl {
    // The state is polled instead.
    fn EventNotify(&self, _event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Shuts the engine down however the thread ends.
struct Engine(IMFMediaEngine);

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: the engine is alive and not used afterwards.
        let _ = unsafe { self.0.Shutdown() };
    }
}

/// The sound or film as a stream, and a name whose extension tells its type.
fn source(path: &Path) -> Result<(IMFByteStream, BSTR)> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    let ogg = ["ogg", "oga", "opus"].contains(&extension.to_ascii_lowercase().as_str());
    if ogg && fs::metadata(path)?.len() <= MAX_VOICE {
        let data = fs::read(path)?;
        if voice::is_ogg(&data) {
            let sound = voice::to_wav(&data)?;
            // SAFETY: the stream copies the sound.
            let stream = unsafe {
                let memory = SHCreateMemStream(Some(&sound)).context("not enough memory")?;
                MFCreateMFByteStreamOnStream(&memory)?
            };
            return Ok((stream, BSTR::from("voice.wav")));
        }
    }
    let name = HSTRING::from(path.as_os_str());
    // SAFETY: a plain call.
    let stream = unsafe {
        MFCreateFile(MF_ACCESSMODE_READ, MF_OPENMODE_FAIL_IF_NOT_EXIST, MF_FILEFLAGS_NONE, &name)?
    };
    Ok((stream, BSTR::from(format!("media.{extension}"))))
}

/// What is cut off a frame on every side
const EDGE: u32 = 1;

/// Films may also begin in black, so an empty picture is shown after this long.
const EMPTY: Duration = Duration::from_secs(1);

fn play(from: Source, silent: bool, inbox: &Receiver<Command>, shared: &Mutex<Shared>) -> Result<()> {
    video::start_media_foundation()?;
    let (stream, name) = match from {
        Source::File(path) => source(&path)?,
        Source::Remote(remote) => (stream::open(remote)?, BSTR::from("media.mp4")),
    };
    // SAFETY: COM calls with valid arguments, all on this thread.
    unsafe {
        let factory: IMFMediaEngineClassFactory =
            CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 2)?;
        let attributes = attributes.context("no attributes")?;
        let notify: IMFMediaEngineNotify = Ignore.into();
        attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        attributes
            .SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
        let flags = if silent { MF_MEDIA_ENGINE_FORCEMUTE.0 as u32 } else { 0 };
        let engine = Engine(factory.CreateInstance(flags, &attributes)?);
        let engine = &engine.0;
        engine.SetLoop(silent)?;
        let silent = silent || std::env::var_os("RUSTGRAM_MUTE").is_some();
        engine.SetMuted(silent)?;
        engine.cast::<IMFMediaEngineEx>()?.SetSourceFromByteStream(&stream, &name)?;
        engine.Play()?;

        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let mut canvas: Option<(IWICBitmap, u32, u32)> = None;
        let mut turns = 0;
        let mut last = None;
        let mut goal = None;
        // When a picture was first asked for in this size, until there is one
        let mut awaited = Some(Instant::now());
        loop {
            match inbox.recv_timeout(Duration::from_millis(8)) {
                // At its end it begins anew.
                Ok(Command::Toggle) if engine.IsPaused().as_bool() || engine.IsEnded().as_bool() => {
                    engine.Play()?
                }
                Ok(Command::Toggle) => engine.Pause()?,
                Ok(Command::Again) => {
                    engine.SetCurrentTime(0.)?;
                    engine.Play()?;
                }
                Ok(Command::Seek(to)) => goal = Some(to),
                Ok(Command::Mute(muted)) => engine.SetMuted(muted || silent)?,
                Ok(Command::Volume(volume)) => engine.SetVolume(volume)?,
                Ok(Command::Turn(quarters)) => (turns, last) = (quarters, None),
                // A step that fails leaves the film where it is.
                Ok(Command::Step(forward)) => {
                    let _ = engine.cast::<IMFMediaEngineEx>().and_then(|engine| engine.FrameStep(forward));
                }
                // So does a picture that cannot be taken.
                Ok(Command::Still) => {
                    let (mut w, mut h) = (0u32, 0u32);
                    let sized = engine.GetNativeVideoSize(Some(&mut w as *mut u32), Some(&mut h as *mut u32));
                    let still = sized.ok().filter(|_| w > 0 && h > 0).and_then(|_| {
                        let format = &GUID_WICPixelFormat32bppPBGRA;
                        let bitmap = imaging.CreateBitmap(w, h, format, WICBitmapCacheOnDemand).ok()?;
                        RgbaImage::from_raw(w, h, drawn(engine, &bitmap, w, h).ok()?)
                    });
                    lock(shared).still = still.map(|picture| motion::opaque_bgra(turned(picture, turns)));
                }
                Ok(Command::Rate(rate)) => {
                    // The default rate also applies to what is still being opened.
                    engine.SetDefaultPlaybackRate(rate)?;
                    engine.SetPlaybackRate(rate)?;
                }
                Ok(Command::Size(w, h)) => {
                    // The engine keeps the shape of the film and leaves black
                    // where a rounded size has another one: that is cut off.
                    let bitmap = imaging.CreateBitmap(
                        w + 2 * EDGE,
                        h + 2 * EDGE,
                        &GUID_WICPixelFormat32bppPBGRA,
                        WICBitmapCacheOnDemand,
                    )?;
                    canvas = Some((bitmap, w, h));
                    last = None;
                    awaited = Some(Instant::now());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            if let Ok(error) = engine.GetError() {
                anyhow::bail!("the engine failed: {} {:?}", error.GetErrorCode(), error.GetExtendedErrorCode());
            }

            // The metadata is known from state 1 on, a picture from 2 on.
            let ready = engine.GetReadyState();
            if ready >= 1
                && let Some(to) = goal.take()
            {
                engine.SetCurrentTime(to)?;
            }
            let mut frame = None;
            if let Some((bitmap, w, h)) = &canvas
                && ready >= 2
                && engine.HasVideo().as_bool()
                && let Ok(time) = engine.OnVideoStreamTick()
                && last != Some(time)
            {
                let (wide, high) = (w + 2 * EDGE, h + 2 * EDGE);
                let pixels = drawn(engine, bitmap, wide, high)?;
                // A busy engine can hand over an empty picture first.
                let empty = pixels.chunks_exact(4).all(|pixel| pixel[..3] == [0; 3]);
                if !empty || awaited.is_none_or(|since| since.elapsed() > EMPTY) {
                    frame = RgbaImage::from_raw(wide, high, pixels)
                        .map(|picture| image::imageops::crop_imm(&picture, EDGE, EDGE, *w, *h).to_image())
                        .map(|picture| motion::opaque_bgra(turned(picture, turns)));
                    last = Some(time);
                    awaited = None;
                }
            }

            let mut shared = lock(shared);
            shared.state.position = engine.GetCurrentTime();
            if ready >= 1 {
                // Streams of unknown length report infinity or NaN.
                shared.state.duration = Some(engine.GetDuration()).filter(|d| d.is_finite()).unwrap_or(0.);
            }
            shared.state.paused = engine.IsPaused().as_bool();
            shared.state.ended = engine.IsEnded().as_bool();
            if frame.is_some() {
                shared.frame = frame;
            }
        }
    }
}

/// What the engine shows at this moment, drawn on a bitmap of this size,
/// without the parts that would be seen through.
///
/// # Safety
/// The engine and the bitmap belong to the thread that calls this.
unsafe fn drawn(
    engine: &IMFMediaEngine,
    bitmap: &IWICBitmap,
    w: u32,
    h: u32,
) -> windows::core::Result<Vec<u8>> {
    let area = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
    let mut pixels = vec![0u8; w as usize * h as usize * 4];
    // SAFETY: the bitmap is as large as the area, and the pixels are as many.
    unsafe {
        engine.TransferVideoFrame(bitmap, None, &area, None)?;
        bitmap.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
    }
    pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
    Ok(pixels)
}

/// A picture turned by quarters against the clock.
pub fn turned(picture: RgbaImage, turns: u8) -> RgbaImage {
    match turns % 4 {
        1 => image::imageops::rotate270(&picture),
        2 => image::imageops::rotate180(&picture),
        3 => image::imageops::rotate90(&picture),
        _ => picture,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_ends_with_what_was_dragged_along() {
        let mut player = Player::start(Track::default(), PathBuf::from("no such file"));
        let held = Rc::new(());
        player.drag(0.5, &held);
        assert!(!player.let_go() && player.progress() == 0.5);
        drop(held);
        assert!(player.let_go() && player.seeking.is_none());
        assert!(!player.let_go());
    }

    fn wait(player: &mut Player, what: &str, done: impl Fn(&Player) -> bool) {
        let start = Instant::now();
        loop {
            player.poll();
            if done(player) {
                return;
            }
            assert!(!player.state.failed && start.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn videos_play_pause_and_seek() {
        // The film is silent.
        let path = std::env::temp_dir().join(format!("rustgram #1 {}.mp4", std::process::id()));
        video::write_sample(&path, 320, 240, 3);
        let mut player = Player::start(Track::default(), path.clone());
        player.resize((160., 120.));
        assert!(!player.begins());
        wait(&mut player, "a frame", |p| p.shown.is_some() && p.state.position > 0.);
        assert!(player.begins() && !player.begins());
        let frame = player.shown.clone().unwrap();
        assert_eq!((frame.size(0).width.0, frame.size(0).height.0), (160, 120));
        let pixels = frame.as_bytes(0).unwrap();
        let at = |x: usize, y: usize| &pixels[(y * 160 + x) * 4..][..4];
        assert!(at(80, 10)[2] > 200 && at(80, 10)[0] < 60, "above: {:?}", at(80, 10));
        assert!(at(80, 110)[0] > 200 && at(80, 110)[2] < 60, "below: {:?}", at(80, 110));
        assert!((player.state.duration - 3.).abs() < 0.2, "{}", player.state.duration);
        player.toggle();
        wait(&mut player, "a pause", |p| p.state.paused);
        player.seek(0.9);
        wait(&mut player, "a jump", |p| p.state.position > 2.5);
        player.toggle();
        wait(&mut player, "the end", |p| p.state.ended);
        drop(player);
        let start = Instant::now();
        // The thread lets go of the file.
        while fs::remove_file(&path).is_err() {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn voice_plays_to_its_end() {
        let path = std::env::temp_dir().join(format!("rustgram-{}.oga", std::process::id()));
        fs::write(&path, voice::write_ogg(&[voice::SILENCE; 40], 960)).unwrap();
        let mut player = Player::start(Track::default(), path.clone());
        wait(&mut player, "the end", |p| p.state.ended);
        assert!((player.state.duration - 0.8).abs() < 0.1, "{}", player.state.duration);
        fs::write(&path, b"OggS nothing").unwrap();
        let mut player = Player::start(Track::default(), path.clone());
        let start = Instant::now();
        while !player.state.failed {
            player.poll();
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(10));
        }
        // What cannot be played has never begun: it is not marked as heard.
        assert!(!player.begins());
        fs::remove_file(path).unwrap();
    }

    /// Saves a frame of the file named by `RUSTGRAM_SAMPLE` next to it.
    #[test]
    #[ignore = "needs a file"]
    fn sample() {
        let path = PathBuf::from(std::env::var("RUSTGRAM_SAMPLE").unwrap());
        let info = video::probe(&path).unwrap();
        let mut player = Player::start(Track::default(), path.clone());
        player.resize((info.width as f32 / 4., info.height as f32 / 4.));
        wait(&mut player, "a frame", |p| p.shown.is_some() && p.state.position > 0.5);
        let frame = player.shown.clone().unwrap();
        let mut pixels = frame.as_bytes(0).unwrap().to_vec();
        pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let (w, h) = (frame.size(0).width.0 as u32, frame.size(0).height.0 as u32);
        println!("{w}x{h} {:?}", player.state);
        RgbaImage::from_raw(w, h, pixels).unwrap().save(path.with_extension("played.png")).unwrap();
    }
}
