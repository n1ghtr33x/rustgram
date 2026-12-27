//! Records voice messages (Opus in Ogg) and round video messages (MP4).
//!
//! A recording lives on threads of its own. Nothing is captured before
//! `Recorder::start`, and everything stops as soon as the recorder is dropped.

use crate::{media::motion, media::video};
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
/// Shorter recordings are taken for a slip of the finger.
const SHORTEST: f32 = 0.7;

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
    /// A still picture for the time before the film is loaded
    Circle { still: Option<PathBuf> },
}

#[derive(Default)]
struct Shared {
    seconds: f32,
    /// From 0 to 1
    level: f32,
    /// What the camera sees
    frame: Option<Arc<RenderImage>>,
    /// What has been recorded when it was last told to wait, to be listened to
    heard: Option<Recording>,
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
    flags: Arc<Flags>,
    shared: Arc<Mutex<Shared>>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // Without `finish` nobody wants the file.
        if !self.flags.stop.swap(true, Ordering::Relaxed) {
            self.flags.discard.store(true, Ordering::Relaxed);
        }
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
        let flags = Arc::<Flags>::default();
        let shared = Arc::<Mutex<Shared>>::default();
        thread::spawn({
            let (flags, shared) = (flags.clone(), shared.clone());
            move || {
                let result = match (circle, pretend) {
                    (true, false) => record_circle(&dir, &flags.stop, &shared),
                    (true, true) => pretend_circle(&dir, &flags.stop, &shared),
                    (false, false) => Microphone::open().and_then(|microphone| {
                        record_voice(&dir, &flags, &shared, |halt, heard| microphone.listen(halt, heard))
                    }),
                    (false, true) => record_voice(&dir, &flags, &shared, pretend_microphone()),
                };
                let discarded = flags.discard.load(Ordering::Relaxed);
                let mut finished = Vec::new();
                let result = result.map(|recording| {
                    recording.filter(|r| {
                        let keep = !discarded && lock(&shared).seconds >= SHORTEST;
                        if !keep {
                            finished.push(r.path.clone());
                            if let Kind::Circle { still: Some(still) } = &r.kind {
                                finished.push(still.clone());
                            }
                        }
                        keep
                    })
                });
                for path in finished {
                    let _ = fs::remove_file(path);
                }
                lock(&shared).result = Some(result);
            }
        });
        Self { circle, seconds: 0., level: 0., shown: None, heard: None, flags, shared }
    }

    /// Stops recording; `poll` returns the result a little later.
    pub fn finish(&self) {
        self.flags.stop.store(true, Ordering::Relaxed);
        self.flags.halt.store(true, Ordering::Relaxed);
    }

    /// Lets a voice message wait: `heard` has what was recorded a little
    /// later. Round messages cannot wait.
    pub fn pause(&self) {
        if !self.circle {
            self.flags.paused.store(true, Ordering::Relaxed);
            self.flags.halt.store(true, Ordering::Relaxed);
        }
    }

    /// Goes on after `pause`, in the same recording.
    pub fn resume(&mut self) {
        self.heard = None;
        lock(&self.shared).heard = None;
        self.flags.halt.store(false, Ordering::Relaxed);
        self.flags.paused.store(false, Ordering::Relaxed);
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
        if let Some(heard) = shared.heard.take() {
            self.heard = Some(heard);
        }
        let old = shared.frame.take().and_then(|frame| self.shown.replace(frame));
        (old, shared.result.take())
    }
}

/// Sound that is made up as fast as a microphone would hear it.
fn pretend_microphone() -> impl FnMut(&AtomicBool, &mut dyn FnMut(&[i16]) -> Result<()>) -> Result<()> {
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

/// A round message of made-up pictures and sound.
fn pretend_circle(dir: &Path, stop: &AtomicBool, shared: &Mutex<Shared>) -> Result<Option<Recording>> {
    let start = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let seconds = start.elapsed().as_secs_f32();
        {
            let mut shared = lock(shared);
            shared.seconds = seconds;
            shared.level = loudness(&tone((seconds * RATE as f32) as usize, FRAME));
            shared.frame = Some(preview(&test_picture(seconds)));
        }
        thread::sleep(Duration::from_millis(33));
    }
    let seconds = lock(shared).seconds;
    fs::create_dir_all(dir)?;
    let path = new_path(dir, "mp4");
    let mut film = FilmWriter::circle(&path)?;
    for n in 0..(seconds * 10.) as u32 {
        let at = n as f32 / 10.;
        film.picture(&test_picture(at), Duration::from_secs_f32(at))?;
    }
    film.sound(&tone(0, (seconds * RATE as f32) as usize))?;
    film.finish()?;
    let kind = Kind::Circle { still: None };
    Ok(Some(Recording { path, seconds: (seconds.round() as i32).max(1), kind }))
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
    let picture = imageops::flip_horizontal(picture);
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
/// is so far lies in a file to be listened to.
fn record_voice(
    dir: &Path,
    flags: &Flags,
    shared: &Mutex<Shared>,
    mut listen: impl FnMut(&AtomicBool, &mut dyn FnMut(&[i16]) -> Result<()>) -> Result<()>,
) -> Result<Option<Recording>> {
    fs::create_dir_all(dir)?;
    let mut voice = VoiceWriter::new()?;
    // The file to listen to, and how much had been recorded when it was written
    let mut heard: Option<(Recording, usize)> = None;
    let (mut loudest, mut since) = (0f32, 0);
    let mut record = |heard: &mut Option<(Recording, usize)>| -> Result<Option<Recording>> {
        while !flags.stop.load(Ordering::Relaxed) {
            if flags.paused.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            listen(&flags.halt, &mut |samples| {
                voice.write(samples)?;
                let mut shared = lock(shared);
                shared.seconds = voice.seconds();
                // kCaptureUpdateDelta: the loudest of every tenth of a second
                (loudest, since) = (loudest.max(loudness(samples)), since + samples.len());
                if since >= RATE as usize / 10 {
                    (shared.level, loudest, since) = (loudest, 0., 0);
                }
                if shared.seconds >= LONGEST_VOICE {
                    flags.stop.store(true, Ordering::Relaxed);
                    flags.halt.store(true, Ordering::Relaxed);
                }
                Ok(())
            })?;
            let waits = flags.paused.load(Ordering::Relaxed) && !flags.stop.load(Ordering::Relaxed);
            if waits && !voice.peaks.is_empty() {
                if let Some((old, _)) = heard.take() {
                    let _ = fs::remove_file(old.path);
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
        let _ = fs::remove_file(old.path);
    }
    result
}

// ---- Round messages ----

/// Writes an MP4 with sound.
pub struct FilmWriter {
    size: (u32, u32),
    writer: IMFSinkWriter,
    video: u32,
    audio: u32,
    /// Samples written so far
    heard: u64,
}

impl FilmWriter {
    /// Samples a second
    pub const RATE: u32 = RATE;

    fn circle(path: &Path) -> Result<Self> {
        Self::create(path, (SIDE, SIDE), 1_000_000, false)
    }

    /// H.265 when `modern`, otherwise H.264.
    pub fn create(path: &Path, size: (u32, u32), bitrate: u32, modern: bool) -> Result<Self> {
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

            let output = sound(&MFAudioFormat_AAC)?;
            output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 12_000)?;
            let audio = writer.AddStream(&output)?;
            let input = sound(&MFAudioFormat_PCM)?;
            input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
            input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 2)?;
            writer.SetInputMediaType(audio, &input, None)?;
            writer.BeginWriting()?;
            Ok(Self { size, writer, video, audio, heard: 0 })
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
            self.write(self.audio, &data, time(self.heard), time(part.len() as u64))?;
            self.heard += part.len() as u64;
        }
        Ok(())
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

fn record_circle(
    dir: &Path,
    stop: &AtomicBool,
    shared: &Mutex<Shared>,
) -> Result<Option<Recording>> {
    fs::create_dir_all(dir)?;
    let mut camera = open_camera(None)?;
    let path = new_path(dir, "mp4");
    let (sender, heard): (Sender<Vec<i16>>, Receiver<Vec<i16>>) = channel();
    // The microphone must not go on listening when the camera fails.
    let end = AtomicBool::new(false);
    let result = thread::scope(|scope| {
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
        let mut film = || -> Result<(FilmWriter, RgbImage)> {
            let still = round_cut(&first);
            let mut writer = FilmWriter::circle(&path)?;
            writer.picture(&still, Duration::ZERO)?;
            loop {
                let Some((_, picture)) = camera.next_frame()? else { break };
                let at = start.elapsed();
                let picture = round_cut(&picture);
                writer.picture(&picture, at)?;
                for samples in heard.try_iter() {
                    writer.sound(&samples)?;
                }
                let frame = preview(&picture);
                let mut shared = lock(shared);
                shared.seconds = at.as_secs_f32();
                shared.frame = Some(frame);
                if stop.load(Ordering::Relaxed) || shared.seconds >= LONGEST_CIRCLE {
                    break;
                }
            }
            Ok((writer, still))
        };
        let film = film();
        end.store(true, Ordering::Relaxed);
        let sound = listener.join().unwrap_or_else(|_| bail!("the microphone thread failed"));
        let (mut writer, still) = film?;
        sound?;
        for samples in heard.try_iter() {
            writer.sound(&samples)?;
        }
        writer.finish()?;
        Ok(still)
    });
    let still = match result {
        Ok(still) => still,
        Err(error) => {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
    };
    let small = new_path(dir, "jpg");
    let still = imageops::thumbnail(&still, 320, 320).save(&small).is_ok().then_some(small);
    let seconds = (lock(shared).seconds.round() as i32).max(1);
    Ok(Some(Recording { path, seconds, kind: Kind::Circle { still } }))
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
