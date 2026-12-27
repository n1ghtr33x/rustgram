//! Voice messages: Opus in an Ogg file, turned into WAV that Windows can play.

use anyhow::{Context as _, Result, ensure};
use opus_pure::OpusDecoder;

/// Opus counts time at this rate whatever the recording was.
const OPUS_RATE: u64 = 48_000;
/// Longer recordings are decoded at a lower rate to save memory.
const LONG: u64 = 10 * 60 * OPUS_RATE;
const LONGEST: u64 = 6 * 3600 * OPUS_RATE;

pub fn is_ogg(data: &[u8]) -> bool {
    data.starts_with(b"OggS")
}

/// Splits the first stream of an Ogg file into packets. Also returns the
/// position of its end.
fn packets(data: &[u8]) -> Result<(Vec<Vec<u8>>, u64)> {
    let (mut packets, mut packet, mut end) = (Vec::new(), Vec::new(), 0);
    let (mut at, mut stream) = (0, None);
    while let Some(head) = data.get(at..at + 27) {
        ensure!(head.starts_with(b"OggS"), "a broken Ogg page");
        let position = u64::from_le_bytes(head[6..14].try_into()?);
        let serial = u32::from_le_bytes(head[14..18].try_into()?);
        let count = head[26] as usize;
        let Some(sizes) = data.get(at + 27..at + 27 + count) else { break };
        at += 27 + count;
        let ours = *stream.get_or_insert(serial) == serial;
        for &size in sizes {
            let Some(part) = data.get(at..at + size as usize) else {
                // Cut short: play what there is.
                return Ok((packets, end));
            };
            at += part.len();
            if ours {
                packet.extend_from_slice(part);
                if size < 255 {
                    packets.push(std::mem::take(&mut packet));
                }
            }
        }
        // All ones mark a page on which no packet ends.
        if ours && position != u64::MAX {
            end = position;
        }
    }
    Ok((packets, end))
}

pub fn to_wav(data: &[u8]) -> Result<Vec<u8>> {
    let (packets, end) = packets(data)?;
    let head = packets.first().filter(|p| p.starts_with(b"OpusHead")).context("not Opus")?;
    let skip = head.get(10..12).context("a short header")?;
    let skip = u16::from_le_bytes([skip[0], skip[1]]) as u64;
    ensure!(end <= LONGEST, "the recording is too long");
    let rate = if end > LONG { 16_000 } else { 48_000 };
    let to_samples = |time: u64| (time * rate / OPUS_RATE) as usize;

    // Voice is mono; the decoder mixes anything else down.
    let mut decoder = OpusDecoder::new(rate as i32, 1)?;
    let mut samples: Vec<i16> = Vec::new();
    let mut buffer = vec![0i16; rate as usize * 120 / 1000]; // the longest packet
    let limit = to_samples(if end > 0 { end } else { LONG });
    // The second packet holds tags.
    for packet in packets.iter().skip(2) {
        if samples.len() >= limit {
            break;
        }
        // A damaged packet is a short silence at worst.
        if let Ok(count) = decoder.decode_s16(packet, buffer.len(), &mut buffer) {
            samples.extend_from_slice(&buffer[..count.min(buffer.len())]);
        }
    }
    samples.truncate(limit);
    samples.drain(..to_samples(skip).min(samples.len()));
    ensure!(!samples.is_empty(), "no sound inside");
    Ok(wav(&samples, rate as u32))
}

fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + size as usize);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// Telegram packs the shape of the sound as 5-bit numbers.
pub fn waveform(packed: &[u8]) -> Vec<u8> {
    let count = packed.len() * 8 / 5;
    (0..count)
        .map(|i| {
            let (byte, shift) = (i * 5 / 8, i * 5 % 8);
            let next = packed.get(byte + 1).copied().unwrap_or(0);
            let pair = u16::from_le_bytes([packed[byte], next]);
            (pair >> shift & 31) as u8
        })
        .collect()
}

/// The other way round, for sending.
pub fn pack(shape: &[u8]) -> Vec<u8> {
    let mut packed = vec![0u8; (shape.len() * 5).div_ceil(8)];
    for (i, value) in shape.iter().enumerate() {
        let (byte, shift) = (i * 5 / 8, i * 5 % 8);
        let [low, high] = (((value & 31) as u16) << shift).to_le_bytes();
        packed[byte] |= low;
        if high != 0 {
            packed[byte + 1] |= high;
        }
    }
    packed
}

/// What stands for a recording whose shape is not known: kWaveformSamplesCount
const SILENT: [u8; 100] = [0; 100];

/// How much taller than msgWaveformMin each bar of a voice message in a
/// bubble is, up to 14, when its shape is `width` wide: PaintWaveform of
/// history_view_document.cpp. A bar and the space after it take 3; each bar
/// stands for the loudest of the samples that fall on it.
pub fn bars(samples: &[u8], width: f32) -> Vec<f32> {
    let samples = if samples.is_empty() { &SILENT[..] } else { samples };
    let size = samples.len() as i32;
    let count = ((width / 3.) as i32).min(size);
    let norm = samples.iter().copied().max().unwrap_or(0) as i32 + 1;
    let (mut out, mut sum, mut loudest) = (Vec::new(), 0, 0);
    for &value in samples {
        let value = value as i32;
        if sum + count < size {
            (loudest, sum) = (loudest.max(value), sum + count);
            continue;
        }
        sum = sum + count - size;
        let near = sum < (count + 1) / 2;
        if near {
            loudest = loudest.max(value);
        }
        out.push(((loudest * 14 + norm / 2) / norm) as f32);
        loudest = if near { 0 } else { value };
    }
    out
}

/// The same for what has just been recorded, whose bars take 4 and are as
/// many as fit, more than there are samples if need be: PaintWaveform of
/// history_view_voice_record_bar.cpp.
pub fn wide_bars(samples: &[u8], width: f32) -> Vec<f32> {
    let samples = if samples.is_empty() { &SILENT[..] } else { samples };
    let size = samples.len() as i32;
    let fit = width / 4.;
    let count = fit as i32;
    if count == 0 {
        return Vec::new();
    }
    let norm = samples.iter().copied().max().unwrap_or(0) as i32 + 1;
    let (mut out, mut at, mut next, mut sum, mut loudest) = (Vec::new(), 0f32, 0, 0, 0);
    for (i, &value) in samples.iter().enumerate() {
        let value = value as i32;
        if i as i32 != next {
            (loudest, sum) = (loudest.max(value), sum + count);
            continue;
        }
        sum += count - size;
        let near = sum < (count + 1) / 2;
        if near {
            loudest = loudest.max(value);
        }
        let bar = ((loudest * 14 + norm / 2) / norm) as f32;
        loudest = if near { 0 } else { value };
        let last = next;
        while last == next {
            at += size as f32 / fit;
            next = at as i32;
            out.push(bar);
        }
    }
    out
}

/// An Ogg file with the given packets, one page each.
#[cfg(test)]
pub fn write_ogg(sound: &[&[u8]], step: u64) -> Vec<u8> {
    let head = [b"OpusHead", &[1, 1, 0, 0][..], &48000u32.to_le_bytes(), &[0, 0, 0]].concat();
    let mut out = Vec::new();
    let all = [&head[..], b"OpusTags\0\0\0\0\0\0\0\0"].into_iter().chain(sound.iter().copied());
    for (i, packet) in all.enumerate() {
        let position = (i as u64).saturating_sub(1) * step;
        out.extend(b"OggS\0\0");
        out.extend(position.to_le_bytes());
        out.extend(7u32.to_le_bytes());
        out.extend((i as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.push((packet.len() / 255 + 1) as u8);
        out.extend(std::iter::repeat_n(255, packet.len() / 255));
        out.push((packet.len() % 255) as u8);
        out.extend_from_slice(packet);
    }
    out
}

/// 20 ms of silence.
#[cfg(test)]
pub const SILENCE: &[u8] = &[0xF8, 0xFF, 0xFE];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opus_becomes_wav() {
        let ogg = write_ogg(&[SILENCE; 50], 960);
        assert!(is_ogg(&ogg));
        let sound = to_wav(&ogg).unwrap();
        assert_eq!(sound.len(), 44 + 48_000 * 2);
        assert_eq!(&sound[..4], b"RIFF");
        // Cut in the middle of a page
        assert!(to_wav(&ogg[..ogg.len() / 2]).is_ok());
        assert!(to_wav(b"OggS").is_err());
        assert!(to_wav(&write_ogg(&[], 960)).is_err());
    }

    #[test]
    fn long_packets_span_segments() {
        let long = vec![1u8; 700];
        let (found, _) = packets(&write_ogg(&[&long, SILENCE], 960)).unwrap();
        assert_eq!(found[2], long);
        assert_eq!(found[3], SILENCE);
    }

    #[test]
    fn waveforms_are_unpacked() {
        // 31, 0, 31, 1 in five bits each, from the lowest bit
        let bits: u32 = 31 | 31 << 10 | 1 << 15;
        assert_eq!(waveform(&bits.to_le_bytes()[..3])[..4], [31, 0, 31, 1]);
        assert!(waveform(&[]).is_empty());
        let shape: Vec<u8> = (0..100u32).map(|i| (i * 7 % 32) as u8).collect();
        assert_eq!(waveform(&pack(&shape))[..100], shape);
        assert_eq!(pack(&shape).len(), 63);
    }

    #[test]
    fn bars_take_the_loudest_of_their_samples() {
        // Two bars of four samples; the loudest is as tall as it gets.
        assert_eq!(bars(&[0, 31, 1, 0], 6.), [14., 0.]);
        // No more bars than samples, and as many as fit.
        assert_eq!(bars(&[31; 100], 900.).len(), 100);
        assert_eq!(bars(&[31; 100], 90.).len(), 30);
        // A recording without a shape is a row of the lowest bars.
        assert_eq!(bars(&[], 30.), [0.; 10]);
        // What was just recorded fills its width, with the same bar again if need be;
        // a sample that is not the loudest of its bar counts for the next one.
        assert_eq!(wide_bars(&[31, 0], 16.), [0., 0., 14., 14.]);
        assert_eq!(wide_bars(&[31; 100], 80.), [14.; 20]);
        assert!(wide_bars(&[31; 100], 3.).is_empty());
    }

    /// Compares the file named by `RUSTGRAM_SAMPLE` with `RUSTGRAM_WAV`.
    #[test]
    #[ignore = "needs a file"]
    fn sample() {
        let read = |name| std::fs::read(std::env::var(name).unwrap()).unwrap();
        let sound = to_wav(&read("RUSTGRAM_SAMPLE")).unwrap();
        println!("{} samples", (sound.len() - 44) / 2);
        std::fs::write(std::env::var("RUSTGRAM_WAV").unwrap(), sound).unwrap();
    }
}
