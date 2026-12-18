//! Mac amp: a NAM model and an optional cab IR, run on the pedal's USB audio in the monitor.

use nam_rs::{Model, NamModel};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Longest cab IR applied on the Mac: about 43 ms at 48 kHz.
pub const MAX_CAB_TAPS: usize = 2048;
/// The pedal's AMP block, turned off while the Mac amp plays.
pub const PEDAL_AMP_BLOCK: usize = 2;
/// TONE3000's NAM amp captures.
pub const TONE3000_AMPS: &str = "https://www.tone3000.com/search?gear=amp&format=nam";
/// Level NAM's own plugin normalizes models to, in dBFS.
const TARGET_LOUDNESS: f32 = -18.;

/// Shared between the UI and the monitor's output callback; outlives monitor restarts.
pub struct Rig {
    /// The audio thread only `try_lock`s this and plays silence for a block when the UI
    /// holds it, which happens only while swapping a model or cab in.
    // ponytail: try_lock handoff, a lock-free swap queue if a swap is ever audible.
    pub amp: Mutex<Amp>,
    pub on: AtomicBool,
    input_gain: AtomicU32,
    output_gain: AtomicU32,
}

impl Default for Rig {
    fn default() -> Self {
        Self {
            amp: Mutex::default(),
            on: AtomicBool::new(false),
            input_gain: AtomicU32::new(1f32.to_bits()),
            output_gain: AtomicU32::new(1f32.to_bits()),
        }
    }
}

impl Rig {
    pub fn set_gains_db(&self, input: f32, output: f32) {
        self.input_gain
            .store(db_to_gain(input).to_bits(), Ordering::Relaxed);
        self.output_gain
            .store(db_to_gain(output).to_bits(), Ordering::Relaxed);
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// Audio thread: processes `buf` when the amp is on; false when it should be left dry.
    pub fn process(&self, buf: &mut [f32]) -> bool {
        if !self.is_on() {
            return false;
        }
        match self.amp.try_lock() {
            Ok(mut amp) => amp.process(
                buf,
                f32::from_bits(self.input_gain.load(Ordering::Relaxed)),
                f32::from_bits(self.output_gain.load(Ordering::Relaxed)),
            ),
            Err(_) => buf.fill(0.),
        }
        true
    }
}

/// What the audio thread runs; the UI swaps parts in under a short lock.
#[derive(Default)]
pub struct Amp {
    pub model: Option<Model>,
    pub cab: Option<Fir>,
    /// Linear gain that brings the model to [`TARGET_LOUDNESS`].
    pub trim: f32,
}

impl Amp {
    /// Runs `buf` (mono) through input gain, model, cab and output gain, in place.
    pub fn process(&mut self, buf: &mut [f32], input_gain: f32, output_gain: f32) {
        for s in buf.iter_mut() {
            *s *= input_gain;
        }
        if let Some(m) = self.model.as_mut() {
            m.process_buffer(buf);
        }
        if let Some(c) = self.cab.as_mut() {
            c.process(buf);
        }
        let out = output_gain * if self.model.is_some() { self.trim } else { 1. };
        for s in buf.iter_mut() {
            *s *= out;
        }
    }
}

/// A loaded model and what the UI shows about it.
pub struct Loaded {
    pub model: Model,
    pub name: String,
    pub detail: String,
    pub rate: f64,
    pub includes_cab: bool,
    pub trim: f32,
}

pub fn load_model(path: &Path) -> Result<Loaded, String> {
    let file = NamModel::from_file(path).map_err(|e| e.to_string())?;
    let meta = file.metadata_typed();
    let model = Model::from_nam(&file).map_err(|e| e.to_string())?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let gear = [meta.gear_make.as_deref(), meta.gear_model.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let by = meta.modeled_by.as_deref().map(|b| format!("by {b}"));
    Ok(Loaded {
        model,
        name: meta.name.clone().unwrap_or_else(|| stem.into_owned()),
        detail: [Some(gear).filter(|g| !g.is_empty()), by]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        rate: file.expected_sample_rate(),
        includes_cab: file.includes_cab() == Some(true),
        trim: trim_for(file.loudness()),
    })
}

/// Gain that brings a model of `loudness` dBFS to the common target; 1.0 when unknown.
pub fn trim_for(loudness: Option<f32>) -> f32 {
    loudness.map_or(1., |l| db_to_gain(TARGET_LOUDNESS - l))
}

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.)
}

/// A cab IR at `rate` Hz, cut to [`MAX_CAB_TAPS`].
pub fn load_cab(path: &Path, rate: u32) -> Result<Fir, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let len = dnafx::ir::wav_len(&bytes, rate)
        .map_err(|e| e.to_string())?
        .clamp(1, MAX_CAB_TAPS);
    let taps = dnafx::ir::resample_wav(&bytes, rate, len).map_err(|e| e.to_string())?;
    Ok(Fir::new(taps.into_iter().map(|t| t as f32).collect()))
}

/// Direct-form convolution with a cab IR, scaled to unit energy so cabs sound equally loud.
// ponytail: direct convolution, ~100M multiply-adds a second at 2048 taps; partitioned FFT if CPU shows.
pub struct Fir {
    taps: Vec<f32>,
    /// The last `taps.len()` inputs, stored twice so every window is one contiguous slice.
    hist: Vec<f32>,
    pos: usize,
}

impl Fir {
    pub fn new(mut taps: Vec<f32>) -> Self {
        let energy = taps.iter().map(|t| t * t).sum::<f32>().sqrt();
        if energy > 0. {
            for t in &mut taps {
                *t /= energy;
            }
        }
        // Newest sample first in the window, so reverse once here.
        taps.reverse();
        let n = taps.len();
        Self {
            taps,
            hist: vec![0.; 2 * n],
            pos: 0,
        }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        let n = self.taps.len();
        for s in buf.iter_mut() {
            self.hist[self.pos] = *s;
            self.hist[self.pos + n] = *s;
            self.pos = (self.pos + 1) % n;
            let window = &self.hist[self.pos..self.pos + n];
            *s = window.iter().zip(&self.taps).map(|(x, t)| x * t).sum();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Amp, Fir, load_model, trim_for};

    #[test]
    fn fir_convolves_across_blocks() {
        // Unit energy: taps 0.6, 0.8.
        let mut fir = Fir::new(vec![3., 4.]);
        let mut a = [1., 0.];
        let mut b = [2., 0.];
        fir.process(&mut a);
        fir.process(&mut b);
        let all = [a, b].concat();
        let want = [0.6, 0.8, 1.2, 1.6];
        for (x, w) in all.iter().zip(want) {
            assert!((x - w).abs() < 1e-6, "{all:?}");
        }
    }

    #[test]
    fn runs_a_model_with_level_matching() {
        let dir = std::env::temp_dir().join(format!("dnafx-macamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tiny.nam");
        std::fs::write(
            &path,
            r#"{"version":"0.5.4","architecture":"Linear","config":{"receptive_field":2,"bias":false},
                "weights":[0.5,0.25],"sample_rate":48000,
                "metadata":{"name":"Tiny","gear_make":"Test","gear_model":"Amp","loudness":-24.0}}"#,
        )
        .unwrap();
        let loaded = load_model(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(loaded.name, "Tiny");
        assert_eq!(loaded.detail, "Test Amp");
        assert_eq!(loaded.rate, 48_000.);
        assert!((loaded.trim - trim_for(Some(-24.))).abs() < 1e-6);
        // 6 dB louder than the -24 dBFS model is to reach -18.
        assert!((loaded.trim - 1.995).abs() < 0.01);

        let mut amp = Amp {
            model: Some(loaded.model),
            cab: None,
            trim: 1.,
        };
        let mut buf = [2., 0., 0.];
        amp.process(&mut buf, 0.5, 1.);
        assert!(
            (buf[0] - 0.5).abs() < 1e-6 && (buf[1] - 0.25).abs() < 1e-6,
            "{buf:?}"
        );
        assert_eq!(trim_for(None), 1.);
    }

    #[test]
    fn rig_leaves_audio_dry_when_off_and_mutes_while_swapping() {
        let rig = super::Rig::default();
        let mut buf = [0.5f32; 4];
        assert!(!rig.process(&mut buf));
        assert_eq!(buf, [0.5; 4]);
        rig.on.store(true, std::sync::atomic::Ordering::Relaxed);
        let swapping = rig.amp.lock().unwrap();
        assert!(rig.process(&mut buf));
        assert_eq!(buf, [0.; 4]);
        drop(swapping);
        rig.set_gains_db(6., 0.);
        let mut buf = [0.25f32; 2];
        assert!(rig.process(&mut buf));
        assert!(
            (buf[0] - 0.25 * super::db_to_gain(6.)).abs() < 1e-6,
            "{buf:?}"
        );
    }

    #[test]
    fn longest_cab_runs_well_ahead_of_real_time() {
        let mut fir = Fir::new(
            (0..super::MAX_CAB_TAPS)
                .map(|i| 1. / (1 + i) as f32)
                .collect(),
        );
        let mut second = vec![0.1f32; 48_000];
        let t = std::time::Instant::now();
        fir.process(&mut second);
        // Unoptimized this took 1.7 s; optimized about 0.09 s.
        assert!(t.elapsed().as_secs_f32() < 0.5, "{:?}", t.elapsed());
    }
}
