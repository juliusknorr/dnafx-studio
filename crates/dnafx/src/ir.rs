//! Custom cabinet IRs: WAV import and the upload messages (command 0xb5).
//!
//! The pedal keeps 512 samples at 44.1 kHz, 24 bit. An upload is five acknowledged steps:
//!
//! ```text
//! b5 00 slot 01 01   start import (slot 0..=9; delete sends b5 00 slot 00 00)
//! b5 01 name[16]     NUL padded
//! b5 02 high[512]    bits 23..16 of every sample
//! b5 03 mid[512]     bits 15..8
//! b5 04 low[512]     bits 7..0
//! ```
//!
//! Samples are sent as they are, without normalizing: a 16-bit WAV arrives as `sample << 8`.
//!
//! Reading the bank (command 0xc0) returns the same three planes per slot, see [`from_planes`].

use crate::frame::Message;
use std::ops::RangeInclusive;

pub const CMD: u8 = 0xb5;
pub const LEN: usize = 512;
pub const RATE: u32 = 44_100;
/// Custom IR slots as the CAB block lists them (effect ids 26..=35).
pub const CAB_SLOTS: RangeInclusive<u8> = 1..=10;
pub const NAME_LEN: usize = 16;

#[derive(Debug, PartialEq)]
pub enum Error {
    Wav(String),
    Slot(u8),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Wav(e) => write!(f, "unsupported WAV file: {e}"),
            Error::Slot(s) => write!(f, "IR slot {s} does not exist, use 1-10"),
        }
    }
}

impl std::error::Error for Error {}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// The first channel of a PCM (16/24/32 bit) or float WAV, as -1.0..1.0, and its rate.
fn read_wav(bytes: &[u8]) -> Result<(Vec<f64>, u32), Error> {
    let bad = |e: &str| Error::Wav(e.to_string());
    if bytes.get(0..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(bad("not a RIFF/WAVE file"));
    }
    let (mut fmt, mut data) = (None, None);
    let mut i = 12;
    while let (Some(id), Some(size)) = (bytes.get(i..i + 4), u32_at(bytes, i + 4)) {
        let body = bytes
            .get(i + 8..(i + 8 + size as usize).min(bytes.len()))
            .unwrap_or(&[]);
        match id {
            b"fmt " => fmt = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        i += 8 + size as usize + (size as usize & 1);
    }
    let (fmt, data) = (
        fmt.ok_or(bad("no fmt chunk"))?,
        data.ok_or(bad("no data chunk"))?,
    );
    let mut format = u16_at(fmt, 0).ok_or(bad("short fmt chunk"))?;
    let channels = u16_at(fmt, 2).ok_or(bad("short fmt chunk"))?.max(1) as usize;
    let rate = u32_at(fmt, 4).ok_or(bad("short fmt chunk"))?;
    let bits = u16_at(fmt, 14).ok_or(bad("short fmt chunk"))?;
    if format == 0xfffe {
        format = u16_at(fmt, 24).ok_or(bad("short extensible fmt chunk"))?;
    }
    let width = bits as usize / 8;
    let sample = |s: &[u8]| -> Option<f64> {
        Some(match (format, bits) {
            (1, 16) => i16::from_le_bytes(s.try_into().ok()?) as f64 / 32_768.,
            (1, 24) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f64 / 8_388_608.,
            (1, 32) => i32::from_le_bytes(s.try_into().ok()?) as f64 / 2_147_483_648.,
            (3, 32) => f32::from_le_bytes(s.try_into().ok()?) as f64,
            _ => return None,
        })
    };
    let samples: Option<Vec<f64>> = data
        .chunks_exact(width * channels)
        .map(|frame| sample(&frame[..width]))
        .collect();
    let samples = samples.ok_or_else(|| Error::Wav(format!("format {format} with {bits} bits")))?;
    Ok((samples, rate))
}

/// The pedal's 512 samples (24 bit, 44.1 kHz) from a WAV file. Other rates are resampled
/// linearly, longer IRs are cut, shorter ones padded with silence.
pub fn from_wav(bytes: &[u8]) -> Result<Vec<i32>, Error> {
    Ok(resample_wav(bytes, RATE, LEN)?
        .into_iter()
        .map(|v| (v * 8_388_608.).round().clamp(-8_388_608., 8_388_607.) as i32)
        .collect())
}

/// The first channel of a WAV file as `len` samples (-1.0..1.0) at `rate` Hz.
// ponytail: linear resampling; a 48 kHz IR loses a little top end, add a windowed sinc if that is audible.
pub fn resample_wav(bytes: &[u8], rate: u32, len: usize) -> Result<Vec<f64>, Error> {
    let (x, source_rate) = read_wav(bytes)?;
    if source_rate == 0 || rate == 0 || x.is_empty() {
        return Err(Error::Wav("no audio".into()));
    }
    let step = source_rate as f64 / rate as f64;
    Ok((0..len)
        .map(|n| {
            let pos = n as f64 * step;
            let (i, t) = (pos as usize, pos.fract());
            let a = x.get(i).copied().unwrap_or(0.);
            let b = x.get(i + 1).copied().unwrap_or(0.);
            a + (b - a) * t
        })
        .collect())
}

/// Length of the audio in a WAV file at `rate` Hz, in samples.
pub fn wav_len(bytes: &[u8], rate: u32) -> Result<usize, Error> {
    let (x, source_rate) = read_wav(bytes)?;
    Ok((x.len() as u64 * rate as u64 / source_rate.max(1) as u64) as usize)
}

fn slot_index(slot: u8) -> Result<u8, Error> {
    if CAB_SLOTS.contains(&slot) {
        Ok(slot - CAB_SLOTS.start())
    } else {
        Err(Error::Slot(slot))
    }
}

/// The five upload steps for custom IR `slot` (1..=10); send each after the previous ack.
pub fn upload(slot: u8, name: &str, samples: &[i32]) -> Result<Vec<Message>, Error> {
    let index = slot_index(slot)?;
    let mut name_bytes: Vec<u8> = name
        .bytes()
        .filter(|b| b.is_ascii_graphic() || *b == b' ')
        .take(NAME_LEN - 1)
        .collect();
    name_bytes.resize(NAME_LEN, 0);
    let plane = |step: u8, shift: u32| {
        let mut args = vec![step];
        args.extend((0..LEN).map(|i| (samples.get(i).copied().unwrap_or(0) >> shift) as u8));
        Message::new(CMD, args)
    };
    Ok(vec![
        Message::new(CMD, [0, index, 1, 1]),
        Message::new(CMD, [&[1u8][..], &name_bytes].concat()),
        plane(2, 16),
        plane(3, 8),
        plane(4, 0),
    ])
}

/// Samples from the high, mid and low planes the pedal stores (3 × 512 bytes).
pub fn from_planes(data: &[u8]) -> Vec<i32> {
    let (hi, rest) = data.split_at(LEN.min(data.len()));
    let (mid, lo) = rest.split_at(LEN.min(rest.len()));
    (0..hi.len())
        .map(|i| {
            let b = [
                hi[i],
                mid.get(i).copied().unwrap_or(0),
                lo.get(i).copied().unwrap_or(0),
                0,
            ];
            i32::from_be_bytes(b) >> 8
        })
        .collect()
}

/// A mono 24-bit 44.1 kHz WAV file.
pub fn to_wav(samples: &[i32]) -> Vec<u8> {
    let data = samples.len() as u32 * 3;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend(b"RIFF");
    w.extend((36 + data).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 3).to_le_bytes());
    w.extend(3u16.to_le_bytes());
    w.extend(24u16.to_le_bytes());
    w.extend(b"data");
    w.extend(data.to_le_bytes());
    for s in samples {
        w.extend(&s.to_le_bytes()[..3]);
    }
    w
}

/// A slot from [`crate::usb::Pedal::read_ir_bank`] that holds no IR.
pub fn is_unused(name: &str, samples: &[i32]) -> bool {
    name == "EMPTY" || samples.iter().all(|&s| s == 0)
}

/// File name for exporting CAB `slot`, e.g. "cab03 My Cab.wav".
pub fn file_name(slot: u8, name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("cab{slot:02} {safe}.wav")
}

/// Clears custom IR `slot` (1..=10).
pub fn delete(slot: u8) -> Result<Message, Error> {
    Ok(Message::new(CMD, [0, slot_index(slot)?, 0, 0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(text: &str) -> Vec<Message> {
        text.lines()
            .map(|l| {
                let b: Vec<u8> = l
                    .split_whitespace()
                    .map(|h| u8::from_str_radix(h, 16).unwrap())
                    .collect();
                Message::new(b[0], &b[1..])
            })
            .collect()
    }

    #[test]
    fn names_export_files_and_spots_unused_slots() {
        assert_eq!(file_name(3, "My/Cab:1"), "cab03 My_Cab_1.wav");
        assert!(is_unused("EMPTY", &[5]));
        assert!(is_unused("X", &[0; 512]));
        assert!(!is_unused("X", &[0, 1]));
    }

    #[test]
    fn planes_and_wav_round_trip() {
        let samples = from_wav(include_bytes!("../tests/data/test-ir.wav")).unwrap();
        let planes: Vec<u8> = upload(1, "x", &samples).unwrap()[2..]
            .iter()
            .flat_map(|m| m.args[1..].to_vec())
            .collect();
        assert_eq!(from_planes(&planes), samples);
        assert!(samples.iter().any(|&s| s < 0));
        assert_eq!(from_wav(&to_wav(&samples)).unwrap(), samples);
    }

    #[test]
    fn upload_matches_reference_bytes() {
        let samples = from_wav(include_bytes!("../tests/data/test-ir.wav")).unwrap();
        let ours = upload(1, "dnafx-test-ir", &samples).unwrap();
        assert_eq!(ours, reference(include_str!("../tests/data/ir-upload.hex")));
        assert_eq!(
            vec![delete(1).unwrap()],
            reference(include_str!("../tests/data/ir-delete.hex"))
        );
    }

    #[test]
    fn resamples_and_refuses_bad_input() {
        // 48 kHz float WAV of a single full-scale-ish impulse at frame 0.
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x03\0\x01\0\x80\xbb\0\0\0\0\0\0\x04\0\x20\0data\x10\0\0\0".to_vec();
        for v in [0.5f32, 0.25, 0., 0.] {
            wav.extend(v.to_le_bytes());
        }
        let s = from_wav(&wav).unwrap();
        assert_eq!(s.len(), LEN);
        // Any rate and length, as the Mac amp loads cabs: 4 frames at 48 kHz are 8 at 96 kHz.
        assert_eq!(wav_len(&wav, 96_000).unwrap(), 8);
        let up = resample_wav(&wav, 96_000, 3).unwrap();
        assert_eq!(up.len(), 3);
        assert!((up[1] - 0.375).abs() < 1e-6, "{up:?}");
        assert_eq!(s[0], 4_194_304);
        // Output frame 1 sits at input position 48000/44100 = 1.088: between 0.25 and 0.
        let expected = (0.25 * (1. - 48_000. / 44_100. + 1.) * 8_388_608f64).round() as i32;
        assert!((s[1] - expected).abs() <= 1, "{} vs {expected}", s[1]);
        assert_eq!(
            from_wav(b"nope"),
            Err(Error::Wav("not a RIFF/WAVE file".into()))
        );
        assert_eq!(upload(11, "x", &s).unwrap_err(), Error::Slot(11));
        assert_eq!(delete(0).unwrap_err(), Error::Slot(0));
    }
}
