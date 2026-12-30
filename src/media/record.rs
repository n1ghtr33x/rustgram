//! Records voice messages (Opus in Ogg) and round video messages (MP4).
//!
//! A recording lives on threads of its own. Nothing is captured before
//! `Recorder::start`, and everything stops as soon as the recorder is dropped.

use crate::{kit::anim::UNIVERSAL_DURATION, media::motion, media::video};
use anyhow::{Context as _, Result, bail, ensure};
use gpui::RenderImage;
use image::{RgbImage, RgbaImage, imageops};
use opus_pure::{Application, MAX_PACKET_BYTES, OggOpusWriter, OpusEncoder, OpusHead};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::{Audio::*, MediaFoundation::*},
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
    },
    core::HSTRING,
};

pub const RATE: u32 = 48_000;
/// 20 ms, the usual length of an Opus packet
const FRAME: usize = RATE as usize / 50;
/// Side of a round message
pub const SIDE: u32 = 400;
/// Telegram allows a minute for round messages.
pub const LONGEST_CIRCLE: f32 = 60.;
/// kAudioVoiceMaxLength: a hundred minutes
const LONGEST_VOICE: f32 = 6000.;
/// kMinSamples and kMinDuration: there is nothing to send in less
pub const SHORTEST: f32 = 0.2;
/// startRecording: nothing is captured before the bar has come.
const APPEARS: Duration = Duration::from_millis(UNIVERSAL_DURATION);
/// kMinithumbsPerSecond of round_video_recorder.cpp, and their side: 23 points
/// at twice the size
const THUMBS: f32 = 5.;
const THUMB: u32 = 46;

/// A finished recording, ready to be sent.
#[derive(Clone, Debug)]
pub struct Recording {
    pub path: PathBuf,
    pub seconds: i32,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub enum Kind {
    /// Loudness from 0 to 31, a hundred numbers
    Voice { shape: Vec<u8> },
    Circle {
        /// A still picture for the time before the film is loaded
        still: Option<PathBuf>,
        /// Small pictures of the film, `THUMBS` for each second, for the bar
        /// where it is listened to
        thumbs: Arc<Vec<RgbImage>>,
    },
}

impl Recording {
    /// Deletes its files, which nobody wants.
    pub fn remove(&self) {
        remove(&self.path);
        if let Kind::Circle { still: Some(still), .. } = &self.kind {
            remove(still);
        }
    }
}

/// The part of a recording that is kept: where it begins and ends, from 0 to 1
pub type Cut = (f32, f32);

#[derive(Default)]
struct Shared {
    seconds: f32,
    /// From 0 to 1
    level: f32,
    /// What the camera sees
    frame: Option<Arc<RenderImage>>,
    /// What has been recorded when it was last told to wait, to be listened to
    heard: Option<Recording>,
    /// What is left of the recording before it goes on or ends
    cut: Option<Cut>,
    /// It is as long as it may be
    full: bool,
    /// What went wrong after something had been made: that waits, to be sent
    /// as it is or to go on.
    trouble: Option<anyhow::Error>,
    /// Set once the threads have finished. Nothing inside means it was too short.
    result: Option<Result<Option<Recording>>>,
}

/// What a recording is told while it goes on
#[derive(Default)]
struct Flags {
    stop: AtomicBool,
    discard: AtomicBool,
    /// It waits, to be listened to or to go on
    paused: AtomicBool,
    /// The microphone is let go of, to stop or to wait
    halt: AtomicBool,
}

pub struct Recorder {
    pub circle: bool,
    pub seconds: f32,
    pub level: f32,
    pub shown: Option<Arc<RenderImage>>,
    /// What there is to listen to while it waits
    pub heard: Option<Recording>,
    /// It has become as long as it may be, and waits
    pub full: bool,
    /// Something went wrong, and what was made before waits
    pub trouble: Option<anyhow::Error>,
    flags: Arc<Flags>,
    shared: Arc<Mutex<Shared>>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Flags {
    fn pause(&self) {
        self.paused.store(true, Ordering::Release);
        self.halt.store(true, Ordering::Relaxed);
    }

    /// Something went wrong: what there is waits, even if it was to be
    /// finished. False if nobody wants it any more.
    fn hold(&self) -> bool {
        self.pause();
        self.stop.store(false, Ordering::SeqCst);
        !self.discard.load(Ordering::SeqCst)
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// Whether the recording is to wait, and not to end
    fn waits(&self) -> bool {
        self.paused.load(Ordering::Acquire) && !self.stopped()
    }
}

/// Deletes a file that was recorded. A player that has just been dropped may
/// still hold it for a moment.
fn remove(path: &Path) {
    for _ in 0..40 {
        if fs::remove_file(path).is_ok() || !path.exists() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // Whoever wants the file waits for the result with the recorder in
        // hand. In this order, because `hold` takes the second one back.
        self.flags.discard.store(true, Ordering::SeqCst);
        self.flags.stop.store(true, Ordering::SeqCst);
        self.flags.halt.store(true, Ordering::Relaxed);
    }
}

impl Recorder {
    /// Opens the microphone, and the camera for a round message, and starts.
    pub fn start(circle: bool, dir: PathBuf) -> Self {
        Self::begin(circle, dir, false)
    }

    /// A recording that captures nothing, for looking at the interface.
    pub fn pretend(circle: bool, dir: PathBuf) -> Self {
        Self::begin(circle, dir, true)
    }

    fn begin(circle: bool, dir: PathBuf, pretend: bool) -> Self {
        Self::run(circle, move |flags, shared| match (circle, pretend) {
            (true, false) => record_circle(&dir, flags, shared, film_camera),
            (true, true) => record_circle(&dir, flags, shared, film_nothing),
            (false, false) => {
                let mut opened = Some(Microphone::open()?);
                record_voice(&dir, flags, shared, |halt, heard| {
                    // One that has failed is opened anew, perhaps another one.
                    let microphone = opened.take().map_or_else(Microphone::open, Ok)?;
                    microphone.listen(halt, heard)?;
                    opened = Some(microphone);
                    Ok(())
                })
            }
            (false, true) => record_voice(&dir, flags, shared, pretend_microphone()),
        })
    }

    /// Records with `work` on a thread of its own, once the bar has come.
    fn run(
        circle: bool,
        work: impl FnOnce(&Flags, &Mutex<Shared>) -> Result<Option<Recording>> + Send + 'static,
    ) -> Self {
        let flags = Arc::<Flags>::default();
        let shared = Arc::<Mutex<Shared>>::default();
        thread::spawn({
            let (flags, shared) = (flags.clone(), shared.clone());
            move || {
                let start = Instant::now();
                while start.elapsed() < APPEARS && !flags.stopped() {
                    thread::sleep(Duration::from_millis(5));
                }
                let result = if flags.stopped() { Ok(None) } else { work(&flags, &shared) };
                let discarded = flags.discard.load(Ordering::Relaxed);
                let result = result.map(|recording| {
                    recording.filter(|made| {
                        let keep = !discarded && lock(&shared).seconds >= SHORTEST;
                        if !keep {
                            made.remove();
                        }
                        keep
                    })
                });
                lock(&shared).result = Some(result);
            }
        });
        Self { circle, seconds: 0., level: 0., shown: None, heard: None, full: false, trouble: None, flags, shared }
    }

    /// Stops recording; `poll` returns the result a little later, or that
    /// part of it which is kept.
    pub fn finish(&self, cut: Option<Cut>) {
        // The one that records looks for it once it sees the flag. What
        // `resume` has left there may not have been cut yet.
        if cut.is_some() {
            lock(&self.shared).cut = cut;
        }
        self.flags.stop.store(true, Ordering::Release);
        self.flags.halt.store(true, Ordering::Relaxed);
    }

    /// Lets the recording wait: `heard` has what there is of it a little later.
    pub fn pause(&self) {
        self.flags.pause();
    }

    /// Goes on after `pause`, in the same recording or in what is kept of it.
    pub fn resume(&mut self, cut: Option<Cut>) {
        self.heard = None;
        {
            let mut shared = lock(&self.shared);
            (shared.heard, shared.cut) = (None, cut);
        }
        self.flags.halt.store(false, Ordering::Relaxed);
        self.flags.paused.store(false, Ordering::Release);
    }

    pub fn paused(&self) -> bool {
        self.flags.paused.load(Ordering::Relaxed)
    }

    /// Takes over the newest state. Returns the picture it replaced, and the
    /// result when the recording is over.
    #[allow(clippy::type_complexity)]
    pub fn poll(&mut self) -> (Option<Arc<RenderImage>>, Option<Result<Option<Recording>>>) {
        let mut shared = lock(&self.shared);
        self.seconds = shared.seconds;
        self.level = shared.level;
        self.full = shared.full;
        if let Some(trouble) = shared.trouble.take() {
            (self.trouble, self.heard) = (Some(trouble), None);
        }
        if let Some(heard) = shared.heard.take() {
            self.heard = Some(heard);
        }
        let old = shared.frame.take().and_then(|frame| self.shown.replace(frame));
        (old, shared.result.take())
    }
}

/// Is given what a microphone hears.
type Hear<'a> = &'a mut dyn FnMut(&[i16]) -> Result<()>;

/// Sound that is made up as fast as a microphone would hear it.
fn pretend_microphone() -> impl FnMut(&AtomicBool, Hear<'_>) -> Result<()> {
    let mut made = 0;
    move |halt, heard| {
        let (start, before) = (Instant::now(), made);
        while !halt.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(20));
            let due = before + (start.elapsed().as_secs_f32() * RATE as f32) as usize;
            // Quiet enough for the loudness to rise and fall
            let sound: Vec<i16> = tone(made, due.saturating_sub(made)).iter().map(|s| s / 5).collect();
            heard(&sound)?;
            made = due.max(made);
        }
        Ok(())
    }
}

/// So many samples of a sound that swells and fades, from the sample `from` on.
fn tone(from: usize, count: usize) -> Vec<i16> {
    (from..from + count)
        .map(|n| {
            let at = n as f32 / RATE as f32;
            ((at * 440. * std::f32::consts::TAU).sin() * 9000. * (at * 3.).sin().abs()) as i16
        })
        .collect()
}

fn test_picture(at: f32) -> RgbImage {
    RgbImage::from_fn(SIDE, SIDE, |x, y| {
        let light = ((x as f32 / 40. + at * 3.).sin() * 60. + 120.) as u8;
        image::Rgb([light, (y / 3) as u8, 160])
    })
}

fn new_path(dir: &Path, extension: &str) -> PathBuf {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    dir.join(format!("recorded-{}-{now}.{extension}", std::process::id()))
}

/// Mirrored, as people expect to see themselves. The recording is not.
fn preview(picture: &RgbImage) -> Arc<RenderImage> {
    drawable(&imageops::flip_horizontal(picture))
}

/// A picture as GPUI draws it
pub fn drawable(picture: &RgbImage) -> Arc<RenderImage> {
    let bgra = picture.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let (w, h) = picture.dimensions();
    motion::opaque_bgra(RgbaImage::from_raw(w, h, bgra).expect("four bytes for each pixel"))
}

// ---- Sound ----

/// The default microphone, set up but not yet listening.
pub struct Microphone {
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

/// The microphone from the settings
pub static CHOSEN: Mutex<Option<String>> = Mutex::new(None);

/// One channel, 16 bits: Windows converts to and from whatever the device has.
pub fn format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: 1, // PCM
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

/// The chosen microphone or speakers. Unplugged ones give way to those of Windows.
pub fn endpoint(flow: EDataFlow, chosen: Option<String>) -> Result<IMMDevice> {
    // SAFETY: COM calls with valid arguments.
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let chosen = chosen.and_then(|id| devices.GetDevice(&HSTRING::from(id)).ok());
        let works = |device: &IMMDevice| {
            device.GetState().is_ok_and(|state| state == DEVICE_STATE_ACTIVE)
        };
        match chosen.filter(works) {
            Some(device) => Ok(device),
            None => Ok(devices.GetDefaultAudioEndpoint(flow, eConsole)?),
        }
    }
}

impl Microphone {
    pub fn open() -> Result<Self> {
        video::start_media_foundation()?;
        let format = format();
        let chosen = CHOSEN.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let device = endpoint(eCapture, chosen).context("no microphone")?;
        // SAFETY: COM calls with valid arguments.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    5_000_000, // half a second, in units of 100 ns
                    0,
                    &format,
                    None,
                )
                .context("the microphone does not open")?;
            Ok(Self::from_client(client)?)
        }
    }

    /// The client has to be set up for listening.
    pub fn from_client(client: IAudioClient) -> windows::core::Result<Self> {
        // SAFETY: a plain COM call.
        let capture = unsafe { client.GetService()? };
        Ok(Self { client, capture })
    }

    /// Listens until `stop` is set and passes on what it hears.
    pub fn listen(&self, stop: &AtomicBool, mut heard: impl FnMut(&[i16]) -> Result<()>) -> Result<()> {
        // SAFETY: COM calls with valid arguments; each buffer is released before
        // the next one is taken and not used afterwards.
        unsafe {
            self.client.Start()?;
            let mut listen = || -> Result<()> {
                while !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(10));
                    while self.capture.GetNextPacketSize()? > 0 {
                        let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                        self.capture.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                        let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                        let samples = if silent || data.is_null() {
                            vec![0; count as usize]
                        } else {
                            std::slice::from_raw_parts(data.cast::<i16>(), count as usize).to_vec()
                        };
                        self.capture.ReleaseBuffer(count)?;
                        heard(&samples)?;
                    }
                }
                Ok(())
            };
            let result = listen();
            let _ = self.client.Stop();
            result
        }
    }
}

/// The loudest sample as the button of the recording wants it: kMaxLevel of
/// history_view_voice_record_button.cpp is as loud as it gets.
fn loudness(samples: &[i16]) -> f32 {
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    peak.min(1800) as f32 / 1800.
}

struct VoiceWriter {
    encoder: OpusEncoder,
    head: OpusHead,
    /// Everything that was encoded: the file is made of it whenever it is
    /// asked for, to listen to and to send.
    packets: Vec<Vec<u8>>,
    /// Samples that do not fill a packet yet
    rest: Vec<i16>,
    packet: Vec<u8>,
    /// The loudest sample of each packet
    peaks: Vec<u16>,
}

impl VoiceWriter {
    fn new() -> Result<Self> {
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip)?;
        encoder.bitrate_bps = 32_000;
        let head = OpusHead::for_encoder(&encoder, RATE);
        let packet = vec![0; MAX_PACKET_BYTES];
        Ok(Self { encoder, head, packets: Vec::new(), rest: Vec::new(), packet, peaks: Vec::new() })
    }

    fn write(&mut self, samples: &[i16]) -> Result<()> {
        self.rest.extend_from_slice(samples);
        let whole = self.rest.len() / FRAME * FRAME;
        for frame in self.rest[..whole].chunks_exact(FRAME) {
            let size = self.encoder.encode_s16(frame, FRAME, &mut self.packet)?;
            self.packets.push(self.packet[..size].to_vec());
            self.peaks.push(frame.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0));
        }
        self.rest.drain(..whole);
        Ok(())
    }

    fn seconds(&self) -> f32 {
        self.peaks.len() as f32 / 50.
    }

    /// Leaves out what lies before and after a part of the recording.
    fn cut(&mut self, (from, till): Cut) {
        let at = |part: f32| (part.clamp(0., 1.) * self.peaks.len() as f32).round() as usize;
        let (from, till) = (at(from), at(till).max(at(from)));
        self.packets = self.packets[from..till].to_vec();
        self.peaks = self.peaks[from..till].to_vec();
    }

    /// Writes what there is so far as a file of its own. More may follow.
    fn save(&mut self, dir: &Path) -> Result<Recording> {
        if !self.rest.is_empty() {
            self.write(&vec![0; FRAME - self.rest.len()])?;
        }
        ensure!(!self.peaks.is_empty(), "nothing was recorded");
        let seconds = (self.seconds().round() as i32).max(1);
        let mut file = OggOpusWriter::new(Vec::new(), self.head.clone())?;
        for packet in &self.packets {
            file.write_packet(packet)?;
        }
        let path = new_path(dir, "ogg");
        fs::write(&path, file.finish()?)?;
        Ok(Recording { path, seconds, kind: Kind::Voice { shape: shape(&self.peaks) } })
    }
}

/// A hundred numbers from 0 to 31 out of any number of peaks.
fn shape(peaks: &[u16]) -> Vec<u8> {
    let loudest = peaks.iter().copied().max().unwrap_or(0).max(1) as u32;
    (0..100)
        .map(|i| {
            let from = i * peaks.len() / 100;
            let to = ((i + 1) * peaks.len() / 100).max(from + 1).min(peaks.len());
            let peak = peaks[from..to].iter().copied().max().unwrap_or(0) as u32;
            (peak * 31 / loudest) as u8
        })
        .collect()
}

/// Records what `listen` hears until it is told to stop. `listen` goes on
/// until the flag it is given is set. While the recording waits, what there
/// is so far lies in a file to be listened to. If `listen` fails, what was
/// heard before waits like that.
fn record_voice(
    dir: &Path,
    flags: &Flags,
    shared: &Mutex<Shared>,
    mut listen: impl FnMut(&AtomicBool, Hear<'_>) -> Result<()>,
) -> Result<Option<Recording>> {
    fs::create_dir_all(dir)?;
    let mut voice = VoiceWriter::new()?;
    // The file to listen to, and how much had been recorded when it was written
    let mut heard: Option<(Recording, usize)> = None;
    let (mut loudest, mut since) = (0f32, 0);
    let mut record = |heard: &mut Option<(Recording, usize)>| -> Result<Option<Recording>> {
        loop {
            if flags.waits() {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            let over = flags.stopped();
            let cut = lock(shared).cut.take();
            if let Some(cut) = cut {
                voice.cut(cut);
                lock(shared).seconds = voice.seconds();
                if let Some((old, _)) = heard.take() {
                    remove(&old.path);
                }
            }
            if over {
                break;
            }
            let listened = listen(&flags.halt, &mut |samples| {
                voice.write(samples)?;
                let mut shared = lock(shared);
                shared.seconds = voice.seconds();
                // kCaptureUpdateDelta: the loudest of every tenth of a second
                (loudest, since) = (loudest.max(loudness(samples)), since + samples.len());
                if since >= RATE as usize / 10 {
                    (shared.level, loudest, since) = (loudest, 0., 0);
                }
                if shared.seconds >= LONGEST_VOICE {
                    shared.full = true;
                    flags.pause();
                }
                Ok(())
            });
            if let Err(error) = listened {
                if voice.seconds() < SHORTEST {
                    return Err(error);
                }
                if !flags.hold() {
                    return Ok(None);
                }
                lock(shared).trouble = Some(error);
            }
            if flags.waits() {
                if voice.peaks.is_empty() {
                    return Ok(None);
                }
                if let Some((old, _)) = heard.take() {
                    remove(&old.path);
                }
                let made = voice.save(dir)?;
                lock(shared).heard = Some(made.clone());
                *heard = Some((made, voice.peaks.len()));
            }
        }
        // A click without a word leaves nothing to write.
        if voice.peaks.is_empty() {
            return Ok(None);
        }
        // Nothing has come since the file that was listened to.
        if let Some((made, _)) = heard.take_if(|(_, length)| *length == voice.peaks.len()) {
            return Ok(Some(made));
        }
        voice.save(dir).map(Some)
    };
    let result = record(&mut heard);
    if let Some((old, _)) = heard {
        remove(&old.path);
    }
    result
}

// ---- Round messages ----

/// Writes an MP4 with sound.
pub struct FilmWriter {
    size: (u32, u32),
    writer: IMFSinkWriter,
    video: u32,
    /// A GIF has none.
    audio: Option<u32>,
    /// Samples written so far
    heard: u64,
    /// Where the last picture ends
    shown: Duration,
}

impl FilmWriter {
    /// Samples a second
    pub const RATE: u32 = RATE;

    fn circle(path: &Path) -> Result<Self> {
        Self::create(path, (SIDE, SIDE), 1_000_000, false)
    }

    /// H.265 when `modern`, otherwise H.264.
    pub fn create(path: &Path, size: (u32, u32), bitrate: u32, modern: bool) -> Result<Self> {
        Self::make(path, size, bitrate, modern, true)
    }

    /// The same, maybe without a place for the sound
    pub fn make(path: &Path, size: (u32, u32), bitrate: u32, modern: bool, sounds: bool) -> Result<Self> {
        video::start_media_foundation()?;
        // SAFETY: COM calls with valid arguments.
        unsafe {
            let name = HSTRING::from(path.as_os_str());
            let writer = MFCreateSinkWriterFromURL(&name, None, None)?;
            let picture = |subtype| -> windows::core::Result<IMFMediaType> {
                let format = MFCreateMediaType()?;
                format.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                format.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                format.SetUINT64(&MF_MT_FRAME_SIZE, (size.0 as u64) << 32 | size.1 as u64)?;
                format.SetUINT64(&MF_MT_FRAME_RATE, 30 << 32 | 1)?;
                format.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
                format.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                Ok(format)
            };
            let sound = |subtype| -> windows::core::Result<IMFMediaType> {
                let format = MFCreateMediaType()?;
                format.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                format.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                format.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                format.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
                format.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
                Ok(format)
            };
            let output =
                picture(if modern { &MFVideoFormat_HEVC } else { &MFVideoFormat_H264 })?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            // A picture that stands on its own each second
            output.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, 30)?;
            let video = writer.AddStream(&output)?;
            let input = picture(&MFVideoFormat_RGB32)?;
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, size.0 * 4)?;
            writer.SetInputMediaType(video, &input, None)?;

            let mut audio = None;
            if sounds {
                let output = sound(&MFAudioFormat_AAC)?;
                output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 12_000)?;
                let stream = writer.AddStream(&output)?;
                let input = sound(&MFAudioFormat_PCM)?;
                input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
                input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 2)?;
                writer.SetInputMediaType(stream, &input, None)?;
                audio = Some(stream);
            }
            writer.BeginWriting()?;
            Ok(Self { size, writer, video, audio, heard: 0, shown: Duration::ZERO })
        }
    }

    fn write(&self, stream: u32, data: &[u8], at: Duration, length: Duration) -> Result<()> {
        // SAFETY: the buffer is as large as the data and unlocked after copying.
        unsafe {
            let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut start = std::ptr::null_mut();
            buffer.Lock(&mut start, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), start, data.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime((at.as_nanos() / 100) as i64)?;
            sample.SetSampleDuration((length.as_nanos() / 100) as i64)?;
            self.writer.WriteSample(stream, &sample)?;
        }
        Ok(())
    }

    pub fn picture(&mut self, picture: &RgbImage, at: Duration) -> Result<()> {
        ensure!(picture.dimensions() == self.size, "wrong size");
        let data: Vec<u8> = picture.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        self.shown = self.shown.max(at + Duration::from_millis(33));
        self.write(self.video, &data, at, Duration::from_millis(33))
    }

    /// The length of the sound so far
    pub fn heard(&self) -> Duration {
        Duration::from_secs_f64(self.heard as f64 / RATE as f64)
    }

    pub fn sound(&mut self, samples: &[i16]) -> Result<()> {
        for part in samples.chunks(RATE as usize / 10) {
            let time = |n: u64| Duration::from_nanos(n * 1_000_000_000 / RATE as u64);
            let data: Vec<u8> = part.iter().flat_map(|s| s.to_le_bytes()).collect();
            if let Some(audio) = self.audio {
                self.write(audio, &data, time(self.heard), time(part.len() as u64))?;
            }
            self.heard += part.len() as u64;
        }
        Ok(())
    }

    /// Silence goes on for as long as the pictures do: a film without any
    /// sound would have no place for it, and could not be joined or cut.
    pub fn finish_whole(mut self) -> Result<()> {
        let silence = self.shown.saturating_sub(self.heard()).as_secs_f64() * RATE as f64;
        self.sound(&vec![0; silence.ceil() as usize])?;
        self.finish()
    }

    pub fn finish(self) -> Result<()> {
        // SAFETY: a plain call.
        unsafe { self.writer.Finalize()? };
        Ok(())
    }
}

/// What identifies a camera and what it is called
fn camera_text(camera: &IMFActivate, what: &windows::core::GUID) -> Option<String> {
    let mut text = windows::core::PWSTR::null();
    let mut length = 0;
    // SAFETY: Windows allocates the text, which is freed after copying.
    unsafe {
        camera.GetAllocatedString(what, &mut text, &mut length).ok()?;
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

fn all_cameras() -> Result<Vec<IMFActivate>> {
    video::start_media_foundation()?;
    // SAFETY: COM calls with valid arguments; the array is freed after its
    // elements have been taken out.
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.context("no attributes")?;
        attributes.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&attributes, &mut list, &mut count)?;
        let cameras: Vec<Option<IMFActivate>> =
            (0..count as usize).map(|i| std::ptr::read(list.add(i))).collect();
        CoTaskMemFree(Some(list.cast()));
        Ok(cameras.into_iter().flatten().collect())
    }
}

/// The ids and names of all cameras
pub fn cameras() -> Vec<(String, String)> {
    let list = all_cameras().unwrap_or_default();
    let about = |camera: &IMFActivate| {
        let id = camera_text(camera, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)?;
        Some((id, camera_text(camera, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)?))
    };
    list.iter().filter_map(about).collect()
}

/// The chosen camera, or the first one that works.
pub fn open_camera(chosen: Option<&str>) -> Result<video::Film> {
    let mut list = all_cameras()?;
    list.sort_by_key(|camera| {
        let id = camera_text(camera, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK);
        chosen.is_none() || id.as_deref() != chosen
    });
    for camera in list {
        // SAFETY: a plain COM call.
        match unsafe { camera.ActivateObject::<IMFMediaSource>() } {
            Ok(source) => return video::Film::from_camera(&source),
            Err(error) => eprintln!("camera: {error}"),
        }
    }
    bail!("no camera")
}

/// The middle of the picture.
fn round_cut(picture: &RgbImage) -> RgbImage {
    let (w, h) = picture.dimensions();
    let side = w.min(h);
    let cut = imageops::crop_imm(picture, (w - side) / 2, (h - side) / 2, side, side).to_image();
    if side > SIDE * 3 / 2 {
        imageops::thumbnail(&cut, SIDE, SIDE)
    } else {
        imageops::resize(&cut, SIDE, SIDE, imageops::FilterType::Triangle)
    }
}

/// A file that is deleted unless it is kept
struct Temp(Option<PathBuf>);

impl Temp {
    fn new(dir: &Path) -> Self {
        Self(Some(new_path(dir, "mp4")))
    }

    fn path(&self) -> &Path {
        self.0.as_deref().unwrap_or(Path::new(""))
    }

    fn keep(mut self) -> PathBuf {
        self.0.take().unwrap_or_default()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            remove(path);
        }
    }
}

/// A round message as far as it has been recorded
struct Round {
    film: Temp,
    seconds: f32,
    thumbs: Vec<RgbImage>,
    still: Option<RgbImage>,
}

impl Round {
    /// What was recorded after a wait is put after what there was before.
    fn join(&self, next: &Round, dir: &Path) -> Result<Self> {
        let film = Temp::new(dir);
        join(&[self.film.path(), next.film.path()], film.path())?;
        let thumbs = [&self.thumbs[..], &next.thumbs[..]].concat();
        Ok(Self { film, seconds: self.seconds + next.seconds, thumbs, still: self.still.clone() })
    }

    /// Leaves out what lies before and after a part.
    fn cut(&self, (from, till): Cut, dir: &Path) -> Result<Self> {
        let film = Temp::new(dir);
        let (from, till) = (from.clamp(0., 1.), till.clamp(0., 1.));
        let still = cut_film(self.film.path(), film.path(), from * self.seconds..till * self.seconds)?;
        let thumb = |part: f32| (part * self.thumbs.len() as f32).round() as usize;
        let thumbs = self.thumbs[thumb(from)..thumb(till).max(thumb(from))].to_vec();
        Ok(Self { film, seconds: (till - from) * self.seconds, thumbs, still: Some(still) })
    }

    fn recording(&self, path: PathBuf, still: Option<PathBuf>) -> Recording {
        let kind = Kind::Circle { still, thumbs: Arc::new(self.thumbs.clone()) };
        Recording { path, seconds: (self.seconds.round() as i32).max(1), kind }
    }
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

/// Puts films from the same writer one after another, as they are encoded.
fn join(parts: &[&Path], to: &Path) -> Result<()> {
    video::start_media_foundation()?;
    // SAFETY: COM calls with valid arguments.
    unsafe {
        let open = |path: &&Path| MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None);
        let readers = parts.iter().map(open).collect::<windows::core::Result<Vec<_>>>()?;
        let first = readers.first().context("nothing to join")?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(to.as_os_str()), None, None)?;
        let mut streams = Vec::new();
        for stream in [VIDEO, AUDIO] {
            let kind = first.GetNativeMediaType(stream, 0)?;
            let place = writer.AddStream(&kind)?;
            writer.SetInputMediaType(place, &kind, None)?;
            streams.push((kind.GetGUID(&MF_MT_MAJOR_TYPE)?, place));
        }
        writer.BeginWriting()?;
        // In units of 100 ns, as all times here
        let mut start = 0;
        for reader in &readers {
            let (mut end, mut open) = (start, streams.len());
            while open > 0 {
                let (mut from, mut flags, mut sample) = (0, 0, None);
                let any = MF_SOURCE_READER_ANY_STREAM.0 as u32;
                reader.ReadSample(any, 0, Some(&mut from), Some(&mut flags), None, Some(&mut sample))?;
                if let Some(sample) = sample {
                    let kind = reader.GetNativeMediaType(from, 0)?.GetGUID(&MF_MT_MAJOR_TYPE)?;
                    let place = streams.iter().find(|(known, _)| *known == kind).context("another stream")?.1;
                    let at = sample.GetSampleTime()?;
                    end = end.max(start + at + sample.GetSampleDuration().unwrap_or(0));
                    sample.SetSampleTime(start + at)?;
                    // Pictures may be stored in another order than they are shown in.
                    if let Ok(decoded) = sample.GetUINT64(&MFSampleExtension_DecodeTimestamp) {
                        sample.SetUINT64(&MFSampleExtension_DecodeTimestamp, decoded.wrapping_add_signed(start))?;
                    }
                    writer.WriteSample(place, &sample)?;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    open -= 1;
                }
                ensure!(flags & MF_SOURCE_READERF_ERROR.0 as u32 == 0, "a part cannot be read");
            }
            start = end;
        }
        writer.Finalize()?;
    }
    Ok(())
}

/// Writes a part of a round message anew, in seconds. Returns its first picture.
fn cut_film(from: &Path, to: &Path, part: std::ops::Range<f32>) -> Result<RgbImage> {
    let mut film = video::Film::open(from)?;
    let sound = video::sound(from, Duration::from_secs_f32(part.end))?;
    let sound = &sound[((part.start * RATE as f32) as usize).min(sound.len())..];
    let mut sound = sound.chunks(RATE as usize / 10);
    let mut writer = FilmWriter::circle(to)?;
    let mut still = None;
    while let Some((at, picture)) = film.next_frame()? {
        let at = at.as_secs_f32() - part.start;
        if at >= part.end - part.start {
            break;
        }
        // Half a picture early is still the picture of the beginning.
        if at < -0.02 {
            continue;
        }
        let at = if still.is_none() { Duration::ZERO } else { Duration::from_secs_f32(at.max(0.)) };
        writer.picture(&picture, at)?;
        still.get_or_insert(picture);
        while writer.heard() <= at {
            let Some(samples) = sound.next() else { break };
            writer.sound(samples)?;
        }
    }
    sound.try_for_each(|samples| writer.sound(samples))?;
    writer.finish_whole()?;
    still.context("nothing is left of the video")
}

/// Hears of every picture and when it came; it is over once that says no.
type Seen<'a> = &'a mut dyn FnMut(f32, &RgbImage) -> bool;

/// Films one stretch into a file, until the flag is set or `seen` says no.
/// The file may be whole even if it fails.
type Take = fn(&Path, &AtomicBool, &Mutex<Shared>, Seen) -> Result<()>;

/// Records a round message with waits in between until it is told to stop.
/// Whatever fails, what was made before waits to be sent or to go on.
fn record_circle(dir: &Path, flags: &Flags, shared: &Mutex<Shared>, take: Take) -> Result<Option<Recording>> {
    fs::create_dir_all(dir)?;
    let mut made: Option<Round> = None;
    loop {
        if flags.waits() {
            thread::sleep(Duration::from_millis(20));
            continue;
        }
        let over = flags.stopped();
        let cut = lock(shared).cut.take();
        let part = cut.map_or(1., |(from, till)| till - from);
        let before = made.as_ref().map_or(0., |round| round.seconds * part);
        lock(shared).seconds = before;
        let keep = |made: &mut Option<Round>| -> Result<()> {
            if let (Some(cut), Some(round)) = (cut, made.as_mut()) {
                *round = round.cut(cut, dir)?;
            }
            Ok(())
        };
        if over {
            // The whole must not be sent in place of the part that is kept.
            let Err(error) = keep(&mut made) else { break };
            if !waits_after(error, &made, flags, shared)? {
                return Ok(None);
            }
            continue;
        }
        let mut next = Round { film: Temp::new(dir), seconds: 0., thumbs: Vec::new(), still: None };
        let (mut any, mut full) = (false, false);
        let taken = take(next.film.path(), &flags.halt, shared, &mut |at, picture| {
            any = true;
            (next.seconds, full) = (at, before + at >= LONGEST_CIRCLE);
            if at * THUMBS >= next.thumbs.len() as f32 {
                next.thumbs.push(imageops::thumbnail(picture, THUMB, THUMB));
            }
            next.still.get_or_insert_with(|| picture.clone());
            let frame = preview(picture);
            let mut shared = lock(shared);
            shared.seconds = (before + at).min(LONGEST_CIRCLE);
            shared.frame = Some(frame);
            !full
        });
        any = any && (taken.is_ok() || video::Film::open(next.film.path()).is_ok());
        // Cutting takes a while, and the camera must not wait for it.
        let kept = keep(&mut made);
        let joined = match &mut made {
            _ if !any => Ok(()),
            Some(round) => round.join(&next, dir).map(|both| *round = both),
            None => {
                made = Some(next);
                Ok(())
            }
        };
        if let Err(error) = taken.and(kept).and(joined) {
            if !waits_after(error, &made, flags, shared)? {
                return Ok(None);
            }
        } else if full && !flags.stopped() {
            lock(shared).full = true;
            flags.pause();
        }
        if flags.waits() {
            let Some(round) = &made else { return Ok(None) };
            lock(shared).heard = Some(round.recording(round.film.path().into(), None));
        }
    }
    let Some(mut round) = made else { return Ok(None) };
    let small = new_path(dir, "jpg");
    let still = round.still.take().map(|still| imageops::thumbnail(&still, 320, 320));
    let still = still.filter(|still| still.save(&small).is_ok()).map(|_| small);
    let film = std::mem::replace(&mut round.film, Temp(None));
    Ok(Some(round.recording(film.keep(), still)))
}

/// Lets a round message wait after something went wrong. False if nobody
/// wants it, and the error itself if there is nothing to keep.
fn waits_after(error: anyhow::Error, made: &Option<Round>, flags: &Flags, shared: &Mutex<Shared>) -> Result<bool> {
    let Some(round) = made.as_ref().filter(|round| round.seconds >= SHORTEST) else { return Err(error) };
    if !flags.hold() {
        return Ok(false);
    }
    let mut shared = lock(shared);
    (shared.trouble, shared.seconds) = (Some(error), round.seconds);
    shared.heard = Some(round.recording(round.film.path().into(), None));
    Ok(true)
}

/// Films with the camera and the microphone.
fn film_camera(path: &Path, halt: &AtomicBool, shared: &Mutex<Shared>, seen: Seen) -> Result<()> {
    let mut camera = open_camera(None)?;
    let mut writer = FilmWriter::circle(path)?;
    let (sender, heard): (Sender<Vec<i16>>, Receiver<Vec<i16>>) = channel();
    // The microphone must not go on listening when the camera fails.
    let end = AtomicBool::new(false);
    thread::scope(|scope| {
        // The camera takes a while to wake up, so the first picture starts the clock.
        let Some((_, first)) = camera.next_frame()? else { bail!("the camera gives no picture") };
        let listener = scope.spawn(|| {
            Microphone::open()?.listen(&end, |samples| {
                lock(shared).level = loudness(samples);
                let _ = sender.send(samples.to_vec());
                Ok(())
            })
        });
        let start = Instant::now();
        let mut film = || -> Result<()> {
            let first = round_cut(&first);
            writer.picture(&first, Duration::ZERO)?;
            seen(0., &first);
            while let Some((_, picture)) = camera.next_frame()? {
                let at = start.elapsed();
                let picture = round_cut(&picture);
                writer.picture(&picture, at)?;
                for samples in heard.try_iter() {
                    writer.sound(&samples)?;
                }
                let over = halt.load(Ordering::Relaxed) || listener.is_finished();
                if !seen(at.as_secs_f32(), &picture) || over {
                    break;
                }
            }
            Ok(())
        };
        let film = film();
        end.store(true, Ordering::Relaxed);
        let sound = listener.join().unwrap_or_else(|_| bail!("the microphone thread failed"));
        for samples in heard.try_iter() {
            writer.sound(&samples)?;
        }
        // What was filmed until something failed is whole nevertheless.
        writer.finish_whole()?;
        film.and(sound)
    })
}

/// Made-up pictures and sound, as fast as a camera would give them.
fn film_nothing(path: &Path, halt: &AtomicBool, shared: &Mutex<Shared>, seen: Seen) -> Result<()> {
    let start = Instant::now();
    let mut film = FilmWriter::circle(path)?;
    let mut heard = 0;
    loop {
        let at = start.elapsed();
        let picture = test_picture(at.as_secs_f32());
        film.picture(&picture, at)?;
        // The writer wants sound for the first picture too.
        let due = ((at.as_secs_f32() * RATE as f32) as usize).max(FRAME);
        let sound = tone(heard, due.saturating_sub(heard));
        heard = heard.max(due);
        film.sound(&sound)?;
        lock(shared).level = loudness(&sound.iter().map(|s| s / 5).collect::<Vec<_>>());
        if !seen(at.as_secs_f32(), &picture) || halt.load(Ordering::Relaxed) {
            return film.finish_whole();
        }
        thread::sleep(Duration::from_millis(33));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::voice;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustgram-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Checked with another decoder than the one from the encoder's crate.
    #[test]
    fn voice_survives_encoding() {
        let dir = dir("record");
        let mut writer = VoiceWriter::new().unwrap();
        let sound = tone(0, 2 * RATE as usize);
        // In uneven pieces, as from a device
        sound.chunks(777).for_each(|part| writer.write(part).unwrap());
        let made = writer.save(&dir).unwrap();
        assert_eq!(made.seconds, 2);
        let Kind::Voice { shape } = &made.kind else { panic!() };
        assert!(shape.len() == 100 && shape.contains(&31) && shape[0] < 10, "{shape:?}");
        let wav = voice::to_wav(&fs::read(&made.path).unwrap()).unwrap();
        let back: Vec<f64> = wav[44..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]) as f64)
            .collect();
        assert!(back.len().abs_diff(sound.len()) <= FRAME * 2, "{}", back.len());
        let likeness = |lag: usize| {
            let pairs = || sound.iter().skip(4800).zip(&back[4800 + lag..]).take(48000);
            let dot: f64 = pairs().map(|(a, b)| *a as f64 * b).sum();
            let a: f64 = pairs().map(|(a, _)| (*a as f64).powi(2)).sum();
            let b: f64 = pairs().map(|(_, b)| b * b).sum();
            dot / (a * b).sqrt()
        };
        let best = (0..60).map(likeness).fold(0., f64::max);
        assert!(best > 0.95, "{best}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn circles_are_written() {
        let dir = dir("circle");
        let path = dir.join("a.mp4");
        let mut writer = FilmWriter::circle(&path).unwrap();
        for n in 0..20 {
            let at = n as f32 / 10.;
            writer.picture(&test_picture(at), Duration::from_secs_f32(at)).unwrap();
        }
        writer.sound(&tone(0, 2 * RATE as usize)).unwrap();
        writer.finish().unwrap();
        let info = video::probe(&path).unwrap();
        assert_eq!((info.width, info.height, info.seconds), (SIDE, SIDE, 2));
        assert!(info.first_frame.is_some());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Waits for what a recording of made-up sound or pictures comes to.
    fn until<T>(recorder: &mut Recorder, mut found: impl FnMut(&mut Recorder) -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(found) = found(recorder) {
                return found;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "nothing came");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Records a little, waits, cuts the first half away, goes on and stops.
    fn in_two_parts(circle: bool) {
        let dir = dir(if circle { "round-parts" } else { "voice-parts" });
        let mut recorder = Recorder::pretend(circle, dir.clone());
        let longer = |than: f32| move |r: &mut Recorder| {
            r.poll();
            (r.seconds > than).then_some(())
        };
        until(&mut recorder, longer(1.));
        recorder.pause();
        let heard = until(&mut recorder, |r| {
            r.poll();
            r.heard.clone()
        });
        let before = recorder.seconds;
        assert!(heard.path.exists() && !recorder.full);
        recorder.resume(Some((0.5, 1.)));
        until(&mut recorder, |r| {
            r.poll();
            (r.seconds < before).then_some(())
        });
        assert!(recorder.heard.is_none());
        until(&mut recorder, longer(1.));
        recorder.finish(None);
        let made = until(&mut recorder, |r| r.poll().1).unwrap().unwrap();
        // The file is as long as the recording says, without what was cut away.
        let long = recorder.seconds;
        assert!(long < before + 0.6, "{long} of {before}");
        assert!(!heard.path.exists());
        if circle {
            let mut film = video::Film::open(&made.path).unwrap();
            let mut last = Duration::ZERO;
            while let Some((at, picture)) = film.next_frame().unwrap() {
                assert!(at >= last && picture.width() == SIDE);
                last = at;
            }
            assert!((last.as_secs_f32() - long).abs() < 0.25, "{last:?} of {long}");
            let sound = video::sound(&made.path, Duration::from_secs(10)).unwrap().len();
            assert!((sound as f32 / RATE as f32 - long).abs() < 0.35, "{sound} of {long}");
            let Kind::Circle { thumbs, still: Some(still) } = &made.kind else { panic!() };
            // A busy machine gets fewer of them.
            assert!(still.exists() && (1..=9).contains(&thumbs.len()), "{}", thumbs.len());
        } else {
            let sound = voice::to_wav(&fs::read(&made.path).unwrap()).unwrap().len() - 44;
            assert!((sound as f32 / 2. / RATE as f32 - long).abs() < 0.1, "{sound} of {long}");
        }
        made.remove();
        // Nothing is left behind.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn voice_waits_is_cut_and_goes_on() {
        in_two_parts(false);
    }

    #[test]
    fn a_round_message_waits_is_cut_and_goes_on() {
        in_two_parts(true);
    }

    fn longer(than: f32) -> impl FnMut(&mut Recorder) -> Option<()> {
        move |r| {
            r.poll();
            (r.seconds > than).then_some(())
        }
    }

    fn written(r: &mut Recorder) -> Option<Recording> {
        r.poll();
        r.heard.clone()
    }

    fn left_in(dir: &Path) -> usize {
        fs::read_dir(dir).unwrap().count()
    }

    /// Sent at once after it has gone on, when the part that is kept may not
    /// have been cut yet: that is cut once, neither twice nor not at all.
    #[test]
    fn what_is_kept_is_cut_once() {
        for circle in [false, true] {
            let dir = dir(if circle { "round-once" } else { "voice-once" });
            let mut recorder = Recorder::pretend(circle, dir.clone());
            until(&mut recorder, longer(1.6));
            recorder.pause();
            until(&mut recorder, written);
            let whole = recorder.seconds;
            recorder.resume(Some((0.5, 1.)));
            recorder.finish(None);
            let made = until(&mut recorder, |r| r.poll().1).unwrap().unwrap();
            let long = recorder.seconds;
            assert!((whole * 0.45..whole * 0.5 + 0.3).contains(&long), "{long} of {whole}");
            made.remove();
            assert_eq!(left_in(&dir), 0);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    /// A recorder that is let go of while the file is made leaves nothing.
    #[test]
    fn what_nobody_waits_for_is_deleted() {
        let dir = dir("voice-dropped");
        let mut recorder = Recorder::pretend(false, dir.clone());
        until(&mut recorder, longer(0.3));
        recorder.finish(None);
        let shared = recorder.shared.clone();
        drop(recorder);
        let start = Instant::now();
        while lock(&shared).result.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(left_in(&dir), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    /// The camera may wait before the microphone has given anything.
    #[test]
    fn a_film_without_sound_can_be_joined_and_cut() {
        let dir = dir("round-silent");
        let film = |name: &str, pictures: usize, sound: usize| {
            let path = dir.join(name);
            let mut writer = FilmWriter::circle(&path).unwrap();
            for n in 0..pictures {
                let at = n as f32 / 30.;
                writer.picture(&test_picture(at), Duration::from_secs_f32(at)).unwrap();
            }
            writer.sound(&tone(0, sound)).unwrap();
            writer.finish_whole().unwrap();
            path
        };
        let one = film("one.mp4", 1, 0);
        let silent = film("silent.mp4", 30, 0);
        let normal = film("normal.mp4", 30, RATE as usize);
        for (parts, long) in [([&one, &normal], 1.03), ([&normal, &silent], 2.), ([&silent, &silent], 2.)] {
            let (both, cut) = (dir.join("both.mp4"), dir.join("cut.mp4"));
            join(&parts.map(PathBuf::as_path), &both).unwrap();
            let heard = |path: &Path| video::sound(path, Duration::from_secs(10)).unwrap().len() as f32 / RATE as f32;
            assert!((heard(&both) - long).abs() < 0.2, "{} of {long}", heard(&both));
            cut_film(&both, &cut, 0.5..1.).unwrap();
            assert!((heard(&cut) - 0.5).abs() < 0.2, "{}", heard(&cut));
            assert!(video::probe(&cut).unwrap().first_frame.is_some());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// The microphone goes away in the middle, is still away when the
    /// recording is to go on, and what was heard before is sent.
    #[test]
    fn voice_outlives_its_microphone() {
        let dir = dir("voice-trouble");
        let mut times = 0;
        let mut recorder = Recorder::run(false, {
            let dir = dir.clone();
            move |flags, shared| {
                record_voice(&dir, flags, shared, |_, heard| {
                    times += 1;
                    if times == 1 {
                        heard(&tone(0, RATE as usize))?;
                    }
                    bail!("no microphone")
                })
            }
        });
        for time in 0..2 {
            let heard = until(&mut recorder, written);
            assert!(recorder.trouble.take().is_some() && recorder.paused(), "{time}");
            assert!(heard.path.exists() && recorder.seconds == 1., "{}", recorder.seconds);
            if time == 0 {
                recorder.resume(None);
            }
        }
        recorder.finish(None);
        let made = until(&mut recorder, |r| r.poll().1).unwrap().unwrap();
        assert_eq!((made.seconds, left_in(&dir)), (1, 1));
        // With nothing made before there is only the error.
        let mut recorder = Recorder::run(false, {
            let dir = dir.clone();
            move |flags, shared| record_voice(&dir, flags, shared, |_, _| bail!("no microphone"))
        });
        assert!(until(&mut recorder, |r| r.poll().1).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Films, and fails when it is asked to go on.
    fn film_once(path: &Path, halt: &AtomicBool, shared: &Mutex<Shared>, seen: Seen) -> Result<()> {
        ensure!(lock(shared).seconds == 0., "no camera");
        film_nothing(path, halt, shared, seen)
    }

    /// Films, and breaks off with the file written.
    fn film_breaks(path: &Path, _: &AtomicBool, shared: &Mutex<Shared>, seen: Seen) -> Result<()> {
        let start = Instant::now();
        let mut enough = |at: f32, picture: &RgbImage| seen(at, picture) && start.elapsed().as_secs_f32() < 0.6;
        film_nothing(path, &AtomicBool::new(false), shared, &mut enough)?;
        bail!("no camera")
    }

    #[test]
    fn a_round_message_outlives_its_camera() {
        for (name, take) in [("round-busy", film_once as Take), ("round-breaks", film_breaks as Take)] {
            let dir = dir(name);
            let mut recorder = Recorder::run(true, {
                let dir = dir.clone();
                move |flags, shared| record_circle(&dir, flags, shared, take)
            });
            until(&mut recorder, longer(0.4));
            if name == "round-busy" {
                recorder.pause();
                until(&mut recorder, written);
                assert!(recorder.trouble.is_none());
                recorder.resume(None);
            }
            let heard = until(&mut recorder, written);
            assert!(recorder.trouble.take().is_some() && heard.path.exists());
            let long = recorder.seconds;
            assert!(long > 0.4);
            // What cannot be cut is not sent whole, but waits again.
            let aside = dir.join("aside");
            fs::rename(&heard.path, &aside).unwrap();
            recorder.finish(Some((0.5, 1.)));
            until(&mut recorder, |r| {
                r.poll();
                r.trouble.take()
            });
            assert!(recorder.paused() && recorder.seconds == long);
            assert_eq!(recorder.heard.as_ref().unwrap().path, heard.path);
            fs::rename(&aside, &heard.path).unwrap();
            recorder.finish(Some((0.5, 1.)));
            let made = until(&mut recorder, |r| r.poll().1).unwrap().unwrap();
            assert!((recorder.seconds - long / 2.).abs() < 0.01);
            made.remove();
            assert_eq!(left_in(&dir), 0);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn pictures_are_cut_square() {
        let wide = RgbImage::from_fn(1280, 720, |x, _| image::Rgb([(x / 6) as u8, 0, 0]));
        let cut = round_cut(&wide);
        assert_eq!(cut.dimensions(), (SIDE, SIDE));
        // Columns 280 to 1000 remain.
        assert!(cut.get_pixel(1, 5)[0].abs_diff(47) < 4 && cut.get_pixel(398, 5)[0].abs_diff(166) < 4);
    }

    /// Sets the microphone up without listening to it.
    #[test]
    #[ignore = "needs a microphone"]
    fn microphone_opens() {
        Microphone::open().unwrap();
    }
}
