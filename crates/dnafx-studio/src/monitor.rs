//! Monitor: plays the pedal's USB audio (OTG port) on the Mac's output device
//! and measures its level.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::HeapRb;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Name of the pedal's USB audio device.
pub const DEVICE_NAME: &str = "DNAfx GiT Core";
/// Device buffer sizes offered in the UI, in frames; 64 is ~1.5 ms at 44.1 kHz.
pub const BUFFER_SIZES: [u32; 4] = [32, 64, 128, 256];
/// Hard cap on queued frames; past it we drop back to the target at once.
const MAX_FRAMES: usize = 512;

type Frame = [f32; 2];

/// Samples kept for the visuals.
const SCOPE_LEN: usize = 2048;

/// The last `SCOPE_LEN` mono samples, as a ring.
#[derive(Default)]
struct Scope {
    buf: Vec<f32>,
    pos: usize,
}

impl Scope {
    fn push(&mut self, x: f32) {
        if self.buf.len() < SCOPE_LEN {
            self.buf.push(x);
        } else {
            self.buf[self.pos] = x;
            self.pos = (self.pos + 1) % SCOPE_LEN;
        }
    }

    fn ordered(&self) -> Vec<f32> {
        let (newer, older) = self.buf.split_at(self.pos);
        [older, newer].concat()
    }
}

/// Peak levels per channel since the UI last read them, recent samples and the output gain.
#[derive(Default)]
pub struct Shared {
    peak: [AtomicU32; 2],
    gain: AtomicU32,
    scope: Mutex<Scope>,
    backlog: AtomicU32,
    dropouts: AtomicU32,
    /// Measured device latency (hardware, safety offset and buffer) per direction, in µs.
    input_latency: AtomicU32,
    output_latency: AtomicU32,
}

impl Shared {
    /// The most recent mono samples, oldest first.
    pub fn scope(&self) -> Vec<f32> {
        self.scope.lock().map(|s| s.ordered()).unwrap_or_default()
    }

    /// Returns and resets the peaks (linear, 0.0..=1.0+).
    pub fn take_peaks(&self) -> [f32; 2] {
        [0, 1].map(|c| f32::from_bits(self.peak[c].swap(0, Ordering::Relaxed)))
    }

    /// Frames waiting between the input and the output right now.
    pub fn backlog(&self) -> u32 {
        self.backlog.load(Ordering::Relaxed)
    }

    /// Times the output ran dry or the system reported an xrun since the monitor started.
    pub fn dropouts(&self) -> u32 {
        self.dropouts.load(Ordering::Relaxed)
    }

    fn dropout(&self) {
        self.dropouts.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_gain_db(&self, db: f32) {
        self.gain
            .store(10f32.powf(db / 20.).to_bits(), Ordering::Relaxed);
    }

    fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }

    fn record_peak(&self, channel: usize, value: f32) {
        let slot = &self.peak[channel];
        let mut cur = slot.load(Ordering::Relaxed);
        while value > f32::from_bits(cur) {
            match slot.compare_exchange_weak(
                cur,
                value.to_bits(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(c) => cur = c,
            }
        }
    }
}

/// Speed trim that keeps the queue near `target` frames despite the two devices' clocks
/// drifting apart: positive plays slightly faster. At most 0.5% (about 9 cents), usually far less.
pub fn drift_trim(avg_backlog: f64, target: f64) -> f64 {
    ((avg_backlog - target) / target * 0.002).clamp(-0.005, 0.005)
}

/// Linear-interpolating sample rate converter for stereo frames.
pub struct Resampler {
    nominal: f64,
    /// Input frames per output frame.
    ratio: f64,
    pos: f64,
    window: [Frame; 2],
}

impl Resampler {
    pub fn new(input_rate: u32, output_rate: u32) -> Self {
        let ratio = input_rate as f64 / output_rate as f64;
        Self {
            nominal: ratio,
            ratio,
            pos: 1.,
            window: [[0.; 2]; 2],
        }
    }

    pub fn trim(&mut self, adjust: f64) {
        self.ratio = self.nominal * (1. + adjust);
    }

    /// Next output frame; `pull` supplies input frames, None means underrun (silence).
    pub fn next(&mut self, mut pull: impl FnMut() -> Option<Frame>) -> Frame {
        while self.pos >= 1. {
            self.window = [self.window[1], pull().unwrap_or([0.; 2])];
            self.pos -= 1.;
        }
        let t = self.pos as f32;
        let [a, b] = self.window;
        self.pos += self.ratio;
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }
}

pub struct Monitor {
    _input: cpal::Stream,
    _output: cpal::Stream,
    pub shared: Arc<Shared>,
    pub output_name: String,
    pub bluetooth: bool,
    pub rate: u32,
    pub output_rate: u32,
    /// Device buffers actually granted, in frames.
    pub input_buffer: u32,
    pub output_buffer: u32,
}

impl Monitor {
    /// End-to-end delay through the Mac in ms: input device, queue, output device. The device
    /// parts are what Core Audio reports (hardware, safety offset, buffer); before the first
    /// callbacks they fall back to the buffer sizes.
    pub fn latency_ms(&self) -> [f32; 3] {
        let ms = |frames: u32, rate: u32| frames as f32 * 1000. / rate as f32;
        let measured = |us: &AtomicU32, fallback: f32| match us.load(Ordering::Relaxed) {
            0 => fallback,
            us => us as f32 / 1000.,
        };
        [
            measured(&self.shared.input_latency, ms(self.input_buffer, self.rate)),
            ms(self.shared.backlog(), self.rate),
            measured(
                &self.shared.output_latency,
                ms(self.output_buffer, self.output_rate),
            ),
        ]
    }
}

/// The device's default config with the buffer size closest to `want` that it supports.
fn small_buffer(cfg: cpal::SupportedStreamConfig, want: u32) -> cpal::StreamConfig {
    let mut config = cfg.config();
    if let cpal::SupportedBufferSize::Range { min, max } = *cfg.buffer_size() {
        config.buffer_size = cpal::BufferSize::Fixed(want.clamp(min, max));
    }
    config
}

fn frames(cfg: &cpal::StreamConfig) -> u32 {
    match cfg.buffer_size {
        cpal::BufferSize::Fixed(n) => n,
        _ => 512,
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Monitor {
    pub fn start(gain_db: f32, buffer: u32, rig: Arc<crate::macamp::Rig>) -> Result<Self, String> {
        let host = cpal::default_host();
        let input = host
            .input_devices()
            .map_err(err)?
            .find(|d| d.to_string() == DEVICE_NAME)
            .ok_or("Pedal audio not found: connect its OTG USB port")?;
        let output = host
            .default_output_device()
            .ok_or("No audio output device")?;
        let output_name = output.to_string();
        if output_name == DEVICE_NAME {
            return Err("The Mac's sound output is the pedal itself; pick another output to avoid a feedback loop".into());
        }
        let bluetooth = output
            .description()
            .is_ok_and(|d| d.interface_type() == cpal::InterfaceType::Bluetooth);

        let in_cfg = small_buffer(input.default_input_config().map_err(err)?, buffer);
        let out_cfg = small_buffer(output.default_output_config().map_err(err)?, buffer);
        let (input_buffer, output_buffer) = (frames(&in_cfg), frames(&out_cfg));
        // Enough for one input delivery plus one output pull, so neither side waits on the other.
        let target = (input_buffer
            + (output_buffer as u64 * in_cfg.sample_rate as u64 / out_cfg.sample_rate as u64)
                as u32) as usize;
        let (in_ch, out_ch) = (in_cfg.channels as usize, out_cfg.channels as usize);

        let shared = Arc::new(Shared::default());
        shared.set_gain_db(gain_db);
        let (mut tx, mut rx) = HeapRb::<Frame>::new(MAX_FRAMES * 4).split();

        let meter = shared.clone();
        let input_stream = input
            .build_input_stream::<f32, _, _>(
                in_cfg,
                move |data, info: &cpal::InputCallbackInfo| {
                    let ts = info.timestamp();
                    let us = ts.callback.duration_since(ts.capture).as_micros() as u32;
                    meter.input_latency.store(us, Ordering::Relaxed);
                    // Never block the audio thread: skip the visuals for this buffer if the UI holds the lock.
                    let mut scope = meter.scope.try_lock().ok();
                    for frame in data.chunks(in_ch) {
                        let f = [frame[0], *frame.get(1).unwrap_or(&frame[0])];
                        meter.record_peak(0, f[0].abs());
                        meter.record_peak(1, f[1].abs());
                        if let Some(s) = scope.as_mut() {
                            s.push((f[0] + f[1]) * 0.5);
                        }
                        let _ = tx.try_push(f);
                    }
                },
                {
                    let shared = shared.clone();
                    move |_| shared.dropout()
                },
                None,
            )
            .map_err(err)?;

        let mut resampler = Resampler::new(in_cfg.sample_rate, out_cfg.sample_rate);
        let mut primed = false;
        let mut avg_backlog = target as f64;
        let gain_src = shared.clone();
        // Room for any callback size macOS hands out, so the audio thread never allocates.
        let mut mono: Vec<f32> = Vec::with_capacity(16_384);
        let output_stream = output
            .build_output_stream::<f32, _, _>(
                out_cfg,
                move |data, info: &cpal::OutputCallbackInfo| {
                    let ts = info.timestamp();
                    let us = ts.playback.duration_since(ts.callback).as_micros() as u32;
                    gain_src.output_latency.store(us, Ordering::Relaxed);
                    let backlog = rx.occupied_len();
                    if backlog > MAX_FRAMES {
                        rx.skip(backlog - target);
                        avg_backlog = target as f64;
                    }
                    avg_backlog += (rx.occupied_len() as f64 - avg_backlog) * 0.01;
                    resampler.trim(drift_trim(avg_backlog, target as f64));
                    gain_src
                        .backlog
                        .store(rx.occupied_len() as u32, Ordering::Relaxed);
                    if !primed {
                        if rx.occupied_len() < target {
                            data.fill(0.);
                            return;
                        }
                        primed = true;
                    }
                    let gain = gain_src.gain();
                    let mut dry = false;
                    let mut next = || {
                        resampler.next(|| {
                            let f = rx.try_pop();
                            dry |= f.is_none();
                            f
                        })
                    };
                    let frames = data.len() / out_ch;
                    if rig.is_on() && frames <= mono.capacity() {
                        mono.clear();
                        mono.extend((0..frames).map(|_| {
                            let f = next();
                            (f[0] + f[1]) * 0.5
                        }));
                        rig.process(&mut mono);
                        for (out, x) in data.chunks_mut(out_ch).zip(&mono) {
                            out.fill((x * gain).clamp(-1., 1.));
                        }
                    } else {
                        for out in data.chunks_mut(out_ch) {
                            let f = next();
                            for (i, s) in out.iter_mut().enumerate() {
                                *s = (f[i.min(1)] * gain).clamp(-1., 1.);
                            }
                        }
                    }
                    if dry {
                        gain_src.dropout();
                    }
                },
                {
                    let shared = shared.clone();
                    move |_| shared.dropout()
                },
                None,
            )
            .map_err(err)?;

        input_stream.play().map_err(err)?;
        output_stream.play().map_err(err)?;
        let rate = in_cfg.sample_rate;
        let output_rate = out_cfg.sample_rate;
        Ok(Self {
            rate,
            output_rate,
            input_buffer,
            output_buffer,
            _input: input_stream,
            _output: output_stream,
            shared,
            output_name,
            bluetooth,
        })
    }
}

/// Peak in dBFS for display, floored at -60.
pub fn to_db(linear: f32) -> f32 {
    (20. * linear.max(1e-6).log10()).max(-60.)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rate_in: u32, rate_out: u32, input: &[f32], n: usize) -> Vec<f32> {
        let mut r = Resampler::new(rate_in, rate_out);
        let mut it = input.iter().map(|&x| [x, -x]);
        (0..n).map(|_| r.next(|| it.next())[0]).collect()
    }

    #[test]
    fn same_rate_passes_samples_through() {
        // One frame of delay from the interpolation window.
        assert_eq!(run(48_000, 48_000, &[1., 2., 3.], 4), [0., 1., 2., 3.]);
    }

    #[test]
    fn upsampling_interpolates() {
        assert_eq!(run(24_000, 48_000, &[2., 4.], 5), [0., 1., 2., 3., 4.]);
    }

    #[test]
    fn drift_trim_speeds_up_when_the_queue_grows_and_is_bounded() {
        assert_eq!(drift_trim(128., 128.), 0.);
        assert!(drift_trim(256., 128.) > 0.);
        assert!(drift_trim(64., 128.) < 0.);
        assert_eq!(drift_trim(1e9, 128.), 0.005);
        assert_eq!(drift_trim(0., 128.), -0.002);
    }

    #[test]
    fn underrun_gives_silence() {
        assert_eq!(run(48_000, 48_000, &[], 3), [0., 0., 0.]);
    }

    #[test]
    fn peaks_and_gain() {
        let s = Shared::default();
        s.record_peak(0, 0.5);
        s.record_peak(0, 0.25);
        assert_eq!(s.take_peaks(), [0.5, 0.]);
        assert_eq!(s.take_peaks(), [0., 0.]);
        s.set_gain_db(20.);
        assert!((s.gain() - 10.).abs() < 1e-4);
        assert_eq!(to_db(1.), 0.);
        assert_eq!(to_db(0.), -60.);
    }

    #[test]
    fn scope_keeps_the_newest_samples_in_order() {
        let mut s = Scope::default();
        for i in 0..SCOPE_LEN + 3 {
            s.push(i as f32);
        }
        let v = s.ordered();
        assert_eq!(v.len(), SCOPE_LEN);
        assert_eq!(v[0], 3.);
        assert_eq!(v[SCOPE_LEN - 1], (SCOPE_LEN + 2) as f32);
    }
}
