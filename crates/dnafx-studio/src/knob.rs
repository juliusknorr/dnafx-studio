//! Rotary knob: drag up/down or scroll to turn.

use gpui_kit::*;
use std::f32::consts::PI;

pub const SIZE: f32 = 64.;
const START: f32 = 0.75 * PI; // 7:30 position
const SWEEP: f32 = 1.5 * PI; // to 4:30

/// Drag payload; the knob's parameter slot.
#[derive(Clone, Copy)]
pub struct KnobDrag(pub usize);

/// Invisible drag preview: knobs turn in place.
pub struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn arc(center: Point<Pixels>, radius: f32, from: f32, to: f32, width: f32) -> Option<Path> {
    let steps = (((to - from).abs() / SWEEP) * 48.).ceil().max(2.) as usize;
    let mut path = PathBuilder::stroke(px(width));
    for i in 0..=steps {
        let a = from + (to - from) * i as f32 / steps as f32;
        let p = center + point(px(radius * a.cos()), px(radius * a.sin()));
        if i == 0 {
            path.move_to(p)
        } else {
            path.line_to(p)
        }
    }
    path.build().ok()
}

/// Paints the knob face for a value in 0.0..=1.0.
pub fn face(fraction: f32, color: Hsla, track: Hsla, cap: Hsla) -> impl IntoElement {
    let fraction = fraction.clamp(0., 1.);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = bounds.center();
            let r = f32::from(bounds.size.width.min(bounds.size.height)) / 2.;
            let ring = r - 4.;
            if let Some(p) = arc(center, ring, START, START + SWEEP, 4.) {
                window.paint_path(p, track);
            }
            if fraction > 0. {
                if let Some(p) = arc(center, ring, START, START + SWEEP * fraction, 4.) {
                    window.paint_path(p, color);
                }
            }
            window.paint_quad(
                fill(
                    Bounds::centered_at(center, size(px(2. * (r - 11.)), px(2. * (r - 11.)))),
                    cap,
                )
                .corner_radii(px(r - 11.)),
            );
            let a = START + SWEEP * fraction;
            let mut pointer = PathBuilder::stroke(px(3.));
            pointer.move_to(center + point(px((r - 24.) * a.cos()), px((r - 24.) * a.sin())));
            pointer.line_to(center + point(px((r - 13.) * a.cos()), px((r - 13.) * a.sin())));
            if let Ok(p) = pointer.build() {
                window.paint_path(p, color);
            }
        },
    )
    .size(px(SIZE))
}
