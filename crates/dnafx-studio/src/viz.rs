//! Audio-reactive visuals: spectrum bands, level, beat flash and an oscilloscope.

use gpui_kit::component::h_flex;
use gpui_kit::*;
use std::f32::consts::PI;

pub const BANDS: usize = 32;
const WINDOW: usize = 1024;
const LOW_HZ: f32 = 60.;
const HIGH_HZ: f32 = 8000.;

/// Band levels in 0.0..=1.0 (-60..0 dBFS) for log-spaced frequencies, via Goertzel on the
/// newest `WINDOW` samples with a Hann window.
pub fn bands(samples: &[f32], rate: f32) -> [f32; BANDS] {
    let x = &samples[samples.len().saturating_sub(WINDOW)..];
    let n = x.len();
    let mut out = [0.; BANDS];
    if n < 64 {
        return out;
    }
    for (b, level) in out.iter_mut().enumerate() {
        let freq = LOW_HZ * (HIGH_HZ / LOW_HZ).powf(b as f32 / (BANDS - 1) as f32);
        let coeff = 2. * (2. * PI * freq / rate).cos();
        let (mut s1, mut s2) = (0f32, 0f32);
        for (i, &v) in x.iter().enumerate() {
            let hann = 0.5 - 0.5 * (2. * PI * i as f32 / (n - 1) as f32).cos();
            let s0 = v * hann + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.);
        // A full-scale sine gives amplitude n/4 with a Hann window.
        let amplitude = power.sqrt() / (n as f32 / 4.);
        *level = ((20. * amplitude.max(1e-6).log10() + 60.) / 60.).clamp(0., 1.);
    }
    out
}

/// Smoothed state the UI draws from, updated about 30 times a second.
#[derive(Default)]
pub struct Viz {
    pub scope: Vec<f32>,
    pub bands: [f32; BANDS],
    /// Overall level, 0.0..=1.0.
    pub level: f32,
    /// 1.0 right after a sudden jump in level, decays to 0.
    pub flash: f32,
    /// Slowly drifting hue for the background, 0.0..1.0.
    pub hue: f32,
}

impl Viz {
    pub fn update(&mut self, scope: Vec<f32>, rate: u32, peak_db: f32) {
        for (shown, new) in self.bands.iter_mut().zip(bands(&scope, rate as f32)) {
            *shown = new.max(*shown * 0.85);
        }
        let level = ((peak_db + 60.) / 60.).clamp(0., 1.);
        self.flash = if level > self.level + 0.12 {
            1.
        } else {
            self.flash * 0.8
        };
        self.level = level.max(self.level * 0.9);
        self.hue = (self.hue + 0.002 + self.level * 0.012).fract();
        self.scope = scope;
    }
}

/// Oscilloscope line across the element.
pub fn scope(samples: Vec<f32>, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let points = 240.min(samples.len());
            if points < 2 {
                return;
            }
            let x = &samples[samples.len() - points * 2..];
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let mut path = PathBuilder::stroke(px(1.5));
            for i in 0..points {
                let v = x[i * 2].clamp(-1., 1.);
                let p = bounds.origin
                    + point(
                        px(w * i as f32 / (points - 1) as f32),
                        px(h * (0.5 - v * 0.45)),
                    );
                if i == 0 {
                    path.move_to(p)
                } else {
                    path.line_to(p)
                }
            }
            if let Ok(p) = path.build() {
                window.paint_path(p, color);
            }
        },
    )
    .size_full()
}

/// Spectrum strip: one bar per band, hue sweeping across.
pub fn spectrum(bands: [f32; BANDS], hue: f32) -> impl IntoElement {
    h_flex()
        .h(px(56.))
        .items_end()
        .gap(px(3.))
        .children(bands.into_iter().enumerate().map(move |(i, v)| {
            let color = hsla((hue + i as f32 / BANDS as f32 * 0.6).fract(), 0.85, 0.6, 1.);
            div()
                .flex_1()
                .h(relative(v.max(0.03)))
                .rounded_t_sm()
                .bg(color)
                .shadow(vec![BoxShadow {
                    color: color.opacity(0.6 * v),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(12.),
                    spread_radius: px(0.),
                    inset: false,
                }])
        }))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui's `test` macro would shadow the std one.
    use super::{BANDS, HIGH_HZ, LOW_HZ, PI, Viz, WINDOW, bands};

    #[test]
    fn sine_peaks_in_its_band_and_silence_is_empty() {
        let rate = 44_100.;
        let freq = LOW_HZ * (HIGH_HZ / LOW_HZ).powf(12. / (BANDS - 1) as f32);
        let sine: Vec<f32> = (0..WINDOW)
            .map(|i| 0.5 * (2. * PI * freq * i as f32 / rate).sin())
            .collect();
        let b = bands(&sine, rate);
        let loudest = b
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.total_cmp(y.1))
            .unwrap()
            .0;
        assert_eq!(loudest, 12);
        assert!((b[12] - 0.9).abs() < 0.03, "-6 dBFS sine, got {}", b[12]);
        assert!(bands(&[0.; WINDOW], rate).iter().all(|&v| v == 0.));
    }

    #[test]
    fn jump_in_level_flashes_then_decays() {
        let mut v = Viz::default();
        v.update(vec![], 44_100, -60.);
        v.update(vec![], 44_100, -6.);
        assert_eq!(v.flash, 1.);
        v.update(vec![], 44_100, -6.);
        assert!(v.flash < 1.);
    }
}
