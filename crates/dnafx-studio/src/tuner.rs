//! Tuner: pitch from the monitor's input samples (YIN), note names and tunings.

const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Lowest and highest pitch searched: drop C on a 7-string up to the high frets.
const MIN_HZ: f32 = 55.;
const MAX_HZ: f32 = 1400.;
/// Quieter input than this (peak) reads as no note.
const GATE: f32 = 0.01;
/// YIN threshold on the normalized difference; lower is stricter.
const THRESHOLD: f32 = 0.15;

pub struct Tuning {
    pub name: &'static str,
    /// MIDI note numbers, low string first.
    pub strings: [u8; 6],
}

pub const TUNINGS: [Tuning; 5] = [
    Tuning {
        name: "Standard",
        strings: [40, 45, 50, 55, 59, 64],
    },
    Tuning {
        name: "Drop D",
        strings: [38, 45, 50, 55, 59, 64],
    },
    Tuning {
        name: "Half step down",
        strings: [39, 44, 49, 54, 58, 63],
    },
    Tuning {
        name: "DADGAD",
        strings: [38, 45, 50, 55, 57, 62],
    },
    Tuning {
        name: "Open G",
        strings: [38, 43, 50, 55, 59, 62],
    },
];

/// Fundamental frequency of `x` (mono, `rate` Hz), or `None` when quiet or unpitched.
// ponytail: O(n·lag) YIN on ~2k samples, ~20x a second on the UI thread; decimate if it ever shows in a profile.
pub fn pitch(x: &[f32], rate: u32) -> Option<f32> {
    if x.iter().fold(0f32, |m, v| m.max(v.abs())) < GATE {
        return None;
    }
    let rate = rate as f32;
    let (min_lag, max_lag) = ((rate / MAX_HZ) as usize, (rate / MIN_HZ) as usize);
    let window = x.len().checked_sub(max_lag + 2)?;
    let diff = |lag: usize| -> f32 {
        (0..window)
            .map(|i| {
                let d = x[i] - x[i + lag];
                d * d
            })
            .sum()
    };
    let d: Vec<f32> = (0..=max_lag + 1).map(diff).collect();
    // Cumulative mean normalized difference.
    let mut sum = 0.;
    let mut cmnd = vec![1f32; d.len()];
    for lag in 1..d.len() {
        sum += d[lag];
        cmnd[lag] = if sum > 0. {
            d[lag] * lag as f32 / sum
        } else {
            1.
        };
    }
    let mut lag = (min_lag.max(2)..=max_lag).find(|&l| cmnd[l] < THRESHOLD)?;
    while lag < max_lag && cmnd[lag + 1] < cmnd[lag] {
        lag += 1;
    }
    // Parabolic interpolation around the minimum.
    let (a, b, c) = (cmnd[lag - 1], cmnd[lag], cmnd[lag + 1]);
    let shift = (a - c) / (2. * (a - 2. * b + c));
    let lag = lag as f32
        + if shift.is_finite() {
            shift.clamp(-1., 1.)
        } else {
            0.
        };
    Some(rate / lag)
}

/// Note number (MIDI, may be fractional) for `hz` with A4 at `a4` Hz.
pub fn midi(hz: f32, a4: f32) -> f32 {
    69. + 12. * (hz / a4).log2()
}

/// Name with octave, e.g. "E2".
pub fn name(note: u8) -> String {
    format!("{}{}", NAMES[note as usize % 12], note as i32 / 12 - 1)
}

/// Nearest note and the offset from it in cents (-50..50).
pub fn nearest(hz: f32, a4: f32) -> (u8, f32) {
    let m = midi(hz, a4);
    let note = m.round();
    (note.clamp(0., 127.) as u8, (m - note) * 100.)
}

/// The string of `tuning` closest to `hz`: its index and the offset from it in cents.
pub fn nearest_string(hz: f32, a4: f32, tuning: &Tuning) -> (usize, f32) {
    let m = midi(hz, a4);
    let (i, s) = tuning
        .strings
        .iter()
        .enumerate()
        .min_by(|a, b| (m - *a.1 as f32).abs().total_cmp(&(m - *b.1 as f32).abs()))
        .expect("six strings");
    (i, (m - *s as f32) * 100.)
}

#[cfg(test)]
mod tests {
    use super::{TUNINGS, name, nearest, nearest_string, pitch};

    fn tone(hz: f32) -> Vec<f32> {
        // A guitar-like tone: fundamental plus strong harmonics.
        (0..2048)
            .map(|i| {
                let t = i as f32 / 44_100. * hz * std::f32::consts::TAU;
                0.3 * t.sin() + 0.25 * (2. * t).sin() + 0.15 * (3. * t).sin()
            })
            .collect()
    }

    #[test]
    fn finds_guitar_pitches_within_a_cent() {
        for hz in [73.42, 82.41, 110., 146.83, 196., 246.94, 329.63, 659.26] {
            let found = pitch(&tone(hz), 44_100).expect("pitch");
            let cents = 1200. * (found / hz).log2();
            assert!(cents.abs() < 1., "{hz} Hz read as {found} Hz");
        }
        assert_eq!(pitch(&vec![0.; 2048], 44_100), None);
    }

    #[test]
    fn names_notes_and_strings() {
        assert_eq!(name(40), "E2");
        assert_eq!(name(61), "C#4");
        let (note, cents) = nearest(442., 440.);
        assert_eq!(note, 69);
        assert!((cents - 7.85).abs() < 0.1);
        let (string, cents) = nearest_string(73.42, 440., &TUNINGS[1]);
        assert_eq!(string, 0);
        assert!(cents.abs() < 0.1);
        let (string, _) = nearest_string(82.41 * 2f32.powf(10. / 1200.), 440., &TUNINGS[0]);
        assert_eq!(string, 0);
    }
}
