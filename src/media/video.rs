//! Looks into video files with Media Foundation, the codecs built into Windows.

use anyhow::{Context as _, Result, anyhow, ensure};
use image::{RgbImage, imageops};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::OnceLock,
    time::Duration,
};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{CoIncrementMTAUsage, StructuredStorage::PROPVARIANT},
    },
    core::{GUID, HSTRING},
};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const SOURCE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;

#[derive(Debug)]
pub struct Info {
    /// As shown, that is after turning the picture upright.
    pub width: u32,
    pub height: u32,
    pub seconds: u32,
    /// Absent when Windows has no codec for the video.
    pub first_frame: Option<RgbImage>,
}

fn has_extension(path: &Path, known: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| known.contains(&e.to_ascii_lowercase().as_str()))
}

/// Telegram plays these; anything else would have to be converted first.
pub fn can_send(path: &Path) -> bool {
    has_extension(path, &["mp4", "m4v", "mov"])
}

/// Whether a file is certainly a video and not, say, a program with a play button.
/// The sender chooses the name, so this is checked before opening it.
pub fn is_video(path: &Path) -> bool {
    can_send(path) || has_extension(path, &["avi", "mkv", "webm", "3gp", "wmv", "mpg", "mpeg", "ts"])
}

/// Starts COM and Media Foundation for all threads, for as long as the program runs.
pub fn start_media_foundation() -> Result<()> {
    static STARTED: OnceLock<windows::core::Result<()>> = OnceLock::new();
    // SAFETY: plain calls without conditions.
    let started = STARTED.get_or_init(|| unsafe {
        CoIncrementMTAUsage()?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)
    });
    started.clone().context("Media Foundation is missing")
}

pub fn probe(path: &Path) -> Result<Info> {
    let mut film = Film::open(path)?;
    let first_frame = match film.next_frame() {
        Ok(frame) => frame.map(|(_, frame)| frame),
        Err(error) => {
            eprintln!("video: no preview: {error:#}");
            None
        }
    };
    let (width, height) = film.size();
    let seconds = film.length.as_secs_f64().round() as u32;
    Ok(Info { width, height, seconds, first_frame })
}

/// Reads the pictures of a video one after another, without sound.
pub struct Film {
    reader: IMFSourceReader,
    /// As coded, before turning
    width: u32,
    height: u32,
    /// Pixels of some videos are not square.
    shown_width: u32,
    turn: u32,
    decoding: bool,
    camera: bool,
    pub length: Duration,
}

// SAFETY: every thread is in the same multithreaded COM apartment, where the
// reader may be called from any of them, and `Film` is its only owner.
unsafe impl Send for Film {}

impl Film {
    pub fn open(path: &Path) -> Result<Self> {
        start_media_foundation()?;
        let name = HSTRING::from(path.as_os_str());
        // SAFETY: COM calls with valid arguments.
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 1)?;
            let attributes = attributes.context("no attributes")?;
            // Converts the frames to RGB.
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromURL(&name, &attributes)?;
            let length = reader.GetPresentationAttribute(SOURCE, &MF_PD_DURATION)?;
            // In units of 100 ns
            let length = Duration::from_nanos(length.Anonymous.Anonymous.Anonymous.uhVal * 100);
            Self::from_reader(reader, length, 0)
        }
    }

    /// Reads from a camera, which has no length and no end.
    pub fn from_camera(source: &IMFMediaSource) -> Result<Self> {
        // SAFETY: COM calls with valid arguments.
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 1)?;
            let attributes = attributes.context("no attributes")?;
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromMediaSource(source, &attributes)?;
            let best = best_type(&reader);
            let mut film = Self::from_reader(reader, Duration::ZERO, best)?;
            film.camera = true;
            Ok(film)
        }
    }

    fn from_reader(reader: IMFSourceReader, length: Duration, kind: u32) -> Result<Self> {
        // SAFETY: COM calls with valid arguments.
        unsafe {
            let native = reader.GetNativeMediaType(VIDEO, kind)?;
            let pair = |value: u64| ((value >> 32) as u32, value as u32);
            let (width, height) = pair(native.GetUINT64(&MF_MT_FRAME_SIZE)?);
            ensure!(
                width > 0 && height > 0 && width <= 16384 && height <= 16384,
                "strange size"
            );
            let shown_width = match native.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO).map(pair) {
                Ok((x, y)) if x > 0 && y > 0 => {
                    (width as u64 * x as u64 / y as u64).clamp(1, 16384) as u32
                }
                _ => width,
            };
            let turn = native.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0);
            Ok(Self { reader, width, height, shown_width, turn, decoding: false, camera: false, length })
        }
    }

    /// As shown, that is after turning the picture upright.
    pub fn size(&self) -> (u32, u32) {
        if self.turn % 180 == 90 {
            (self.height, self.shown_width)
        } else {
            (self.shown_width, self.height)
        }
    }

    fn start_decoding(&mut self) -> Result<()> {
        // SAFETY: COM calls with valid arguments.
        unsafe {
            self.reader.SetStreamSelection(ALL, false)?;
            self.reader.SetStreamSelection(VIDEO, true)?;
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            if self.camera {
                // Otherwise it might choose another size.
                let size = (self.width as u64) << 32 | self.height as u64;
                wanted.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            }
            self.reader.SetCurrentMediaType(VIDEO, None, &wanted)?;
        }
        self.decoding = true;
        Ok(())
    }

    /// The next picture and its time, or nothing at the end.
    pub fn next_frame(&mut self) -> Result<Option<(Duration, RgbImage)>> {
        if !self.decoding {
            self.start_decoding()?;
        }
        for _ in 0..100 {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            // SAFETY: COM calls with valid arguments; the buffer stays locked while
            // its bytes are being copied.
            unsafe {
                self.reader.ReadSample(
                    VIDEO,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut time),
                    Some(&mut sample),
                )?;
                let Some(sample) = sample else {
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                        return Ok(None);
                    }
                    continue;
                };
                // Decoders may round the size up, and rows may go from the bottom.
                let format = self.reader.GetCurrentMediaType(VIDEO)?;
                let coded = (format.GetUINT64(&MF_MT_FRAME_SIZE)? >> 32) as usize;
                let stride = format
                    .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                    .map_or(coded as i32 * 4, |stride| stride as i32);
                let step = stride.unsigned_abs() as usize;
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut start, mut size) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut start, None, Some(&mut size))?;
                let data = std::slice::from_raw_parts(start, size as usize);
                let rows = data.len() / step.max(1);
                let fits = rows >= self.height as usize && step >= self.width as usize * 4;
                let frame = fits.then(|| {
                    RgbImage::from_fn(self.width, self.height, |x, y| {
                        let row = if stride < 0 { rows - 1 - y as usize } else { y as usize };
                        let at = row * step + x as usize * 4;
                        image::Rgb([data[at + 2], data[at + 1], data[at]])
                    })
                });
                buffer.Unlock()?;
                let frame = frame.context("the frame is too small")?;
                let time = Duration::from_nanos(time.max(0) as u64 * 100);
                return Ok(Some((time, upright(frame, self.shown_width, self.turn))));
            }
        }
        Err(anyhow!("no frames"))
    }

    pub fn rewind(&mut self) -> Result<()> {
        self.seek(Duration::ZERO)
    }

    /// The next picture is the last one before `to` that stands on its own.
    pub fn seek(&mut self, to: Duration) -> Result<()> {
        go_to(&self.reader, to)
    }
}

fn go_to(reader: &IMFSourceReader, to: Duration) -> Result<()> {
    // SAFETY: a position in the usual units, of 100 ns.
    unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((to.as_nanos() / 100) as i64))? };
    Ok(())
}

/// How good a size and speed of a camera is: 720 lines and 30 pictures a second
/// are enough, and speed is worth more than size.
fn worth(width: u32, height: u32, speed: f32) -> (bool, u32, i32) {
    let lines = width.min(height);
    (speed >= 24., lines.min(720), -(lines.max(720) as i32))
}

/// The number of the best type that the camera has
fn best_type(reader: &IMFSourceReader) -> u32 {
    let pair = |value: u64| ((value >> 32) as u32, value as u32);
    // SAFETY: COM calls with valid arguments.
    let types = (0..500).map_while(|i| unsafe { reader.GetNativeMediaType(VIDEO, i).ok() });
    let rated = types.enumerate().filter_map(|(i, kind)| {
        // SAFETY: as above.
        let (size, speed) = unsafe {
            (kind.GetUINT64(&MF_MT_FRAME_SIZE).ok()?, kind.GetUINT64(&MF_MT_FRAME_RATE).ok()?)
        };
        let ((width, height), (count, seconds)) = (pair(size), pair(speed));
        Some((worth(width, height, count as f32 / seconds.max(1) as f32), i as u32))
    });
    // The first one among equals
    rated.max_by_key(|(worth, i)| (*worth, std::cmp::Reverse(*i))).map_or(0, |(_, i)| i)
}

fn upright(frame: RgbImage, shown_width: u32, turn: u32) -> RgbImage {
    let frame = if shown_width == frame.width() {
        frame
    } else {
        imageops::thumbnail(&frame, shown_width, frame.height())
    };
    match turn {
        90 => imageops::rotate90(&frame),
        180 => imageops::rotate180(&frame),
        270 => imageops::rotate270(&frame),
        _ => frame,
    }
}

/// The sound of a file from a moment on, as one channel with 48000 samples a second
pub struct Sound {
    reader: IMFSourceReader,
    begin: Duration,
}

impl Sound {
    const STREAM: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    const RATE: u32 = 48000;

    pub fn open(path: &Path, begin: Duration) -> Result<Self> {
        start_media_foundation()?;
        // SAFETY: COM calls with valid arguments.
        let reader = unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None)?;
            reader.SetStreamSelection(ALL, false)?;
            reader.SetStreamSelection(Self::STREAM, true)?;
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            wanted.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            wanted.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, Self::RATE)?;
            wanted.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
            wanted.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
            wanted.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, Self::RATE * 2)?;
            reader.SetCurrentMediaType(Self::STREAM, None, &wanted)?;
            reader
        };
        if !begin.is_zero() {
            go_to(&reader, begin)?;
        }
        Ok(Self { reader, begin })
    }

    /// The next part, or nothing at the end
    pub fn next(&mut self) -> Result<Option<Vec<i16>>> {
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            // SAFETY: COM calls with valid arguments; the buffer stays locked
            // while its bytes are being copied.
            let mut samples: Vec<i16> = unsafe {
                self.reader.ReadSample(Self::STREAM, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
                match sample {
                    Some(sample) => {
                        let buffer = sample.ConvertToContiguousBuffer()?;
                        let (mut start, mut size) = (std::ptr::null_mut(), 0);
                        buffer.Lock(&mut start, None, Some(&mut size))?;
                        let data = std::slice::from_raw_parts(start, size as usize);
                        let samples = data.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
                        buffer.Unlock()?;
                        samples
                    }
                    None => Vec::new(),
                }
            };
            // It goes on from a little before the moment that was asked for.
            let early = self.begin.saturating_sub(Duration::from_nanos(time.max(0) as u64 * 100));
            let early = (early.as_secs_f64() * Self::RATE as f64) as usize;
            samples.drain(..early.min(samples.len()));
            if !samples.is_empty() {
                return Ok(Some(samples));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }
}

/// The same all at once, up to a length
pub fn sound(path: &Path, longest: Duration) -> Result<Vec<i16>> {
    let most = (longest.as_secs_f64() * Sound::RATE as f64) as usize;
    let mut sound = Sound::open(path, Duration::ZERO)?;
    let mut samples = Vec::new();
    while samples.len() < most
        && let Some(part) = sound.next()?
    {
        samples.extend(part);
    }
    samples.truncate(most);
    Ok(samples)
}

/// Moves the index of an MP4 before its pictures, so that it can be watched
/// while it downloads.
pub fn index_first(path: &Path) -> Result<()> {
    if can_stream(path) {
        return Ok(());
    }
    let data = std::fs::read(path)?;
    let number = |at: usize| u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    let (mut parts, mut at) = (Vec::new(), 0);
    while at + 8 <= data.len() {
        let size = match number(at) {
            0 => data.len() - at,
            1 if at + 16 <= data.len() => ((number(at + 8) as usize) << 32) | number(at + 12) as usize,
            size => size as usize,
        };
        ensure!(size >= 8 && size <= data.len() - at, "a broken file");
        parts.push((&data[at + 4..at + 8], at..at + size));
        at += size;
    }
    let find = |name: &[u8]| parts.iter().find(|(part, _)| *part == name).map(|(_, range)| range.clone());
    let index = find(b"moov").context("no index")?;
    let body = find(b"mdat").context("no pictures")?;
    ensure!(index.start > body.start, "a strange order");
    let mut moved = data[index.clone()].to_vec();
    shift_offsets(&mut moved, index.len() as u32)?;
    let made = [&data[..body.start], &moved, &data[body.start..index.start], &data[index.end..]].concat();
    Ok(std::fs::write(path, made)?)
}

/// Adds to the places in a file that an index speaks of.
fn shift_offsets(part: &mut [u8], by: u32) -> Result<()> {
    let number = |data: &[u8], at: usize| {
        data.get(at..at + 4).map(|n| u32::from_be_bytes(n.try_into().unwrap())).context("cut off")
    };
    let mut at = 8;
    while at + 8 <= part.len() {
        let size = number(part, at)? as usize;
        ensure!(size >= 8 && size <= part.len() - at, "a broken index");
        let name: [u8; 4] = part[at + 4..at + 8].try_into().unwrap();
        let inner = &mut part[at..at + size];
        match &name {
            b"trak" | b"mdia" | b"minf" | b"stbl" => shift_offsets(inner, by)?,
            b"stco" => {
                for i in 0..number(inner, 12)? as usize {
                    let place = 16 + i * 4;
                    let moved = number(inner, place)?.checked_add(by).context("too large")?;
                    inner[place..place + 4].copy_from_slice(&moved.to_be_bytes());
                }
            }
            b"co64" => {
                for i in 0..number(inner, 12)? as usize {
                    let place = 16 + i * 8;
                    let old = inner.get(place..place + 8).context("cut off")?;
                    let moved = u64::from_be_bytes(old.try_into().unwrap()) + by as u64;
                    inner[place..place + 8].copy_from_slice(&moved.to_be_bytes());
                }
            }
            _ => {}
        }
        at += size;
    }
    Ok(())
}

/// Whether an MP4 can be watched while it downloads: its index comes first.
pub fn can_stream(path: &Path) -> bool {
    let check = || -> std::io::Result<bool> {
        let mut file = File::open(path)?;
        for _ in 0..64 {
            let mut head = [0; 16];
            file.read_exact(&mut head[..8])?;
            let mut size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as i64;
            let mut read = 8;
            if size == 1 {
                file.read_exact(&mut head[8..])?;
                size = u64::from_be_bytes(head[8..].try_into().unwrap()) as i64;
                read = 16;
            }
            match &head[4..8] {
                b"moov" => return Ok(true),
                b"mdat" => return Ok(false),
                _ if size < read => return Ok(false),
                _ => file.seek(SeekFrom::Current(size - read))?,
            };
        }
        Ok(false)
    };
    check().unwrap_or(false)
}

/// Writes a short MP4: red above, blue below.
#[cfg(test)]
pub fn write_sample(path: &Path, width: u32, height: u32, seconds: u32) {
    let color = |_, _, y| if y < height / 2 { [255, 0, 0] } else { [0, 0, 255] };
    write_film(path, width, height, seconds, color);
}

/// Writes a short MP4 whose pixels depend on the frame number, x and y.
#[cfg(test)]
pub fn write_film(
    path: &Path,
    width: u32,
    height: u32,
    seconds: u32,
    color: impl Fn(u32, u32, u32) -> [u8; 3],
) {
    const RATE: u32 = 10;
    unsafe {
        start_media_foundation().unwrap();
        let writer =
            MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, None).unwrap();
        let format = |subtype| {
            let format = MFCreateMediaType().unwrap();
            format.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            format.SetGUID(&MF_MT_SUBTYPE, subtype).unwrap();
            format.SetUINT64(&MF_MT_FRAME_SIZE, (width as u64) << 32 | height as u64).unwrap();
            format.SetUINT64(&MF_MT_FRAME_RATE, (RATE as u64) << 32 | 1).unwrap();
            format.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1).unwrap();
            format.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).unwrap();
            format
        };
        let output = format(&MFVideoFormat_H264);
        output.SetUINT32(&MF_MT_AVG_BITRATE, 1_000_000).unwrap();
        let stream = writer.AddStream(&output).unwrap();
        let input = format(&MFVideoFormat_RGB32);
        input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4).unwrap();
        writer.SetInputMediaType(stream, &input, None).unwrap();
        writer.BeginWriting().unwrap();
        let size = width * height * 4;
        for n in 0..RATE * seconds {
            let buffer = MFCreateMemoryBuffer(size).unwrap();
            let mut start = std::ptr::null_mut();
            buffer.Lock(&mut start, None, None).unwrap();
            let pixels = std::slice::from_raw_parts_mut(start, size as usize);
            for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
                let [r, g, b] = color(n, i as u32 % width, i as u32 / width);
                pixel.copy_from_slice(&[b, g, r, 255]);
            }
            buffer.Unlock().unwrap();
            buffer.SetCurrentLength(size).unwrap();
            let sample = MFCreateSample().unwrap();
            sample.AddBuffer(&buffer).unwrap();
            let step = 10_000_000 / RATE as i64;
            sample.SetSampleTime(n as i64 * step).unwrap();
            sample.SetSampleDuration(step).unwrap();
            writer.WriteSample(stream, &sample).unwrap();
        }
        writer.Finalize().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_size_of_a_camera_is_chosen() {
        let sizes = [(640, 480, 30.), (1920, 1080, 5.), (1280, 720, 30.), (1920, 1080, 30.), (1280, 720, 10.)];
        let best = sizes.into_iter().max_by_key(|(w, h, speed)| worth(*w, *h, *speed));
        assert_eq!(best, Some((1280, 720, 30.)));
    }

    #[test]
    fn videos_are_probed() {
        let path = std::env::temp_dir().join(format!("rustgram-{}.mp4", std::process::id()));
        write_sample(&path, 320, 240, 2);
        let info = probe(&path).unwrap();
        assert_eq!((info.width, info.height, info.seconds), (320, 240, 2));
        let frame = info.first_frame.unwrap();
        let [r, _, b] = frame.get_pixel(160, 20).0;
        assert!(r > 200 && b < 60, "above: {r} {b}");
        let [r, _, b] = frame.get_pixel(160, 220).0;
        assert!(r < 60 && b > 200, "below: {r} {b}");
        std::fs::write(&path, b"not a video").unwrap();
        assert!(probe(&path).is_err());
        assert!(!can_stream(&path));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn only_videos_are_opened() {
        assert!(is_video(Path::new("a/b.MP4")) && is_video(Path::new("b.webm")));
        for name in ["a.exe", "video.mp4.exe", "a.lnk", "mp4", "a.html", ""] {
            assert!(!is_video(Path::new(name)), "{name}");
        }
    }
}
