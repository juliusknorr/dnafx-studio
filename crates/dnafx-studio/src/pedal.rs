//! Chain blocks drawn as stompboxes. One look for now; a style picker would add siblings of `simple`.

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use gpui_kit::{black, white};

/// Narrowest a pedal gets before the chain breaks into two rows.
pub const MIN_WIDTH: f32 = 84.;
const HEIGHT: f32 = 156.;
const LED_ON: u32 = 0xff3b30;
const INK: u32 = 0x161616;

pub struct Pedal {
    pub index: usize,
    pub color: Hsla,
    pub icon: &'static str,
    pub kind: SharedString,
    pub effect: SharedString,
    pub on: bool,
    pub selected: bool,
    pub changed: bool,
    /// Spectrum band level while the monitor runs.
    pub band: Option<f32>,
}

/// Pedals per row: all in one when they fit at `MIN_WIDTH`, else split in two with the longer row first.
pub fn per_row(count: usize, available: f32, overhead: f32) -> usize {
    if available >= count as f32 * MIN_WIDTH + overhead {
        count
    } else {
        count.div_ceil(2)
    }
}

/// Compact enclosure: LED, big icon, labels, round footswitch. `on_footswitch` toggles bypass.
pub fn simple(
    p: Pedal,
    on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let ink: Hsla = rgb(INK).into();
    let led: Hsla = rgb(LED_ON).into();
    let body = if p.on {
        p.color
    } else {
        p.color.grayscale().opacity(0.55)
    };
    v_flex()
        .id(("block", p.index))
        .flex_1()
        .flex_basis(px(0.))
        .min_w(px(MIN_WIDTH))
        .h(px(HEIGHT))
        .pt_2()
        .pb_3()
        .px_2()
        .items_center()
        .gap_1()
        .rounded_lg()
        .cursor_pointer()
        .bg(body)
        .border_2()
        .border_color(if p.selected {
            white()
        } else {
            black().opacity(0.4)
        })
        .shadow(vec![BoxShadow {
            color: match p.band {
                Some(band) if p.on => p.color.opacity(0.2 + 0.6 * band),
                _ => black().opacity(0.5),
            },
            offset: point(px(0.), px(if p.band.is_some() { 0. } else { 3. })),
            blur_radius: px(p.band.map_or(6., |band| 4. + 28. * band)),
            spread_radius: px(0.),
            inset: false,
        }])
        .when(!p.selected, |d| {
            d.hover(|d| d.border_color(white().opacity(0.7)))
        })
        .child(
            h_flex()
                .w_full()
                .justify_between()
                // Amber dot: edited since the last save.
                .child(
                    div()
                        .size_2()
                        .rounded_full()
                        .when(p.changed, |d| d.bg(rgb(0xffb347))),
                )
                .child(
                    div()
                        .size_2p5()
                        .rounded_full()
                        .border_1()
                        .border_color(ink.opacity(0.6))
                        .bg(if p.on { led } else { led.opacity(0.15) })
                        .when(p.on, |d| d.shadow(crate::glow(led))),
                )
                .child(div().size_2()),
        )
        .child(
            Icon::empty()
                .path(p.icon)
                .size_8()
                .text_color(ink.opacity(0.8)),
        )
        .child(div().flex_1())
        .child(
            div()
                .w_full()
                .text_center()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(ink.opacity(0.75))
                .truncate()
                .child(p.kind),
        )
        .child(
            div()
                .w_full()
                .text_center()
                .text_xs()
                .text_color(ink)
                .truncate()
                .child(p.effect),
        )
        .child(
            div()
                .id(("footswitch", p.index))
                .mt_1()
                .size_8()
                .rounded_full()
                .border_2()
                .border_color(rgb(0x5a5a5a))
                .bg(rgb(0xc9c9c9))
                .flex()
                .items_center()
                .justify_center()
                .hover(|d| d.bg(rgb(0xe2e2e2)))
                .active(|d| d.bg(rgb(0x9a9a9a)))
                .child(div().size_4().rounded_full().bg(rgb(0xa8a8a8)))
                .on_click(move |e, window, cx| {
                    cx.stop_propagation();
                    on_footswitch(e, window, cx);
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::{MIN_WIDTH, per_row};

    #[test]
    fn splits_into_two_rows_when_narrow() {
        let one_row = 9. * MIN_WIDTH + 100.;
        assert_eq!(per_row(9, one_row, 100.), 9);
        assert_eq!(per_row(9, one_row - 1., 100.), 5);
    }
}
