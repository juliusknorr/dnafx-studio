//! Chain blocks drawn as stompboxes, in the look picked in the advanced panel.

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
    /// Short name and position (0..=1) of the first parameters.
    pub knobs: Vec<(SharedString, f32)>,
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Style {
    #[default]
    Simple,
    Compact,
}

impl Style {
    pub const ALL: [Style; 2] = [Style::Simple, Style::Compact];

    pub fn name(self) -> &'static str {
        match self {
            Style::Simple => "Simple",
            Style::Compact => "Compact",
        }
    }

    /// Saved name back to a style; anything unknown is the default.
    pub fn from_name(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.name() == name.trim())
            .unwrap_or_default()
    }

    pub fn load() -> Self {
        Self::from_name(&crate::prefs::read("pedal-style"))
    }

    pub fn save(self) -> std::io::Result<()> {
        crate::prefs::write("pedal-style", self.name())
    }

    pub fn render(
        self,
        p: Pedal,
        on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        match self {
            Style::Simple => simple(p, on_footswitch),
            Style::Compact => compact(p, on_footswitch),
        }
    }
}

/// Pedals per row: all in one when they fit at `MIN_WIDTH`, else split in two with the longer row first.
pub fn per_row(count: usize, available: f32, overhead: f32) -> usize {
    if available >= count as f32 * MIN_WIDTH + overhead {
        count
    } else {
        count.div_ceil(2)
    }
}

/// Body shared by all styles: size, colour, selection border, shadow or spectrum glow.
fn enclosure(p: &Pedal) -> Stateful<Div> {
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
}

fn status_led(on: bool) -> Div {
    let led: Hsla = rgb(LED_ON).into();
    div()
        .size_2p5()
        .rounded_full()
        .border_1()
        .border_color(rgb(INK))
        .bg(if on { led } else { led.opacity(0.15) })
        .when(on, |d| d.shadow(crate::glow(led)))
}

/// Amber dot: edited since the last save.
fn changed_dot(changed: bool) -> Div {
    div()
        .size_2()
        .rounded_full()
        .when(changed, |d| d.bg(rgb(0xffb347)))
}

/// Clickable area that toggles bypass without also selecting the pedal.
fn footswitch(
    index: usize,
    on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(("footswitch", index))
        .cursor_pointer()
        .on_click(move |e, window, cx| {
            cx.stop_propagation();
            on_footswitch(e, window, cx);
        })
}

/// LED, big icon, labels, round metal footswitch.
pub fn simple(
    p: Pedal,
    on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let ink: Hsla = rgb(INK).into();
    enclosure(&p)
        .pt_2()
        .pb_3()
        .px_2()
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .child(changed_dot(p.changed))
                .child(status_led(p.on))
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
            footswitch(p.index, on_footswitch)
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
                .child(div().size_4().rounded_full().bg(rgb(0xa8a8a8))),
        )
}

/// Classic compact pedal: knobs on top, the lower half is a ridged treadle that is the footswitch,
/// with a black label band at its foot.
pub fn compact(
    p: Pedal,
    on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let ink: Hsla = rgb(INK).into();
    let ridge = || {
        div()
            .w_3_4()
            .h(px(2.))
            .rounded_full()
            .bg(black().opacity(0.22))
    };
    let knobs = p.knobs.iter().take(3).map(|(name, fraction)| {
        v_flex().items_center().child(mini_knob(*fraction)).child(
            div()
                .text_size(px(8.))
                .text_color(ink.opacity(0.8))
                .child(name.clone()),
        )
    });
    enclosure(&p)
        .p_1()
        .child(
            h_flex()
                .w_full()
                .px_1()
                .justify_between()
                .child(status_led(p.on))
                .child(changed_dot(p.changed)),
        )
        .child(h_flex().h(px(32.)).gap_1().children(knobs))
        .child(
            footswitch(p.index, on_footswitch)
                .flex_1()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .pt_1()
                .rounded_md()
                .overflow_hidden()
                .bg(black().opacity(0.12))
                .border_t_2()
                .border_color(black().opacity(0.3))
                .hover(|d| d.bg(black().opacity(0.06)))
                .active(|d| d.bg(black().opacity(0.25)))
                .child(
                    Icon::empty()
                        .path(p.icon)
                        .size_5()
                        .text_color(ink.opacity(0.7)),
                )
                .child(ridge())
                .child(ridge())
                .child(ridge())
                .child(div().flex_1())
                .child(
                    v_flex()
                        .w_full()
                        .px_1()
                        .py_0p5()
                        .bg(ink)
                        .text_center()
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(white())
                                .truncate()
                                .child(p.effect),
                        )
                        .child(
                            div()
                                .text_size(px(8.))
                                .text_color(white().opacity(0.6))
                                .truncate()
                                .child(p.kind),
                        ),
                ),
        )
}

/// Small black knob with a white pointer.
fn mini_knob(fraction: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let c = bounds.center();
            let r = f32::from(bounds.size.width.min(bounds.size.height)) / 2.;
            window.paint_quad(fill(bounds, rgb(0x3a3a3a)).corner_radii(px(r)));
            window.paint_quad(
                fill(
                    Bounds::centered_at(c, size(px(2. * r - 4.), px(2. * r - 4.))),
                    rgb(INK),
                )
                .corner_radii(px(r - 2.)),
            );
            let a = crate::knob::START + crate::knob::SWEEP * fraction.clamp(0., 1.);
            let mut pointer = PathBuilder::stroke(px(1.5));
            pointer.move_to(c + point(px(0.3 * r * a.cos()), px(0.3 * r * a.sin())));
            pointer.line_to(c + point(px((r - 2.) * a.cos()), px((r - 2.) * a.sin())));
            if let Ok(path) = pointer.build() {
                window.paint_path(path, white());
            }
        },
    )
    .size(px(20.))
}

#[cfg(test)]
mod tests {
    use super::{MIN_WIDTH, Style, per_row};

    #[test]
    fn splits_into_two_rows_when_narrow() {
        let one_row = 9. * MIN_WIDTH + 100.;
        assert_eq!(per_row(9, one_row, 100.), 9);
        assert_eq!(per_row(9, one_row - 1., 100.), 5);
    }

    #[test]
    fn saved_style_names_load_back() {
        for s in Style::ALL {
            assert_eq!(Style::from_name(s.name()), s);
        }
        assert_eq!(Style::from_name("Compact\n"), Style::Compact);
        assert_eq!(Style::from_name("junk"), Style::Simple);
        assert_eq!(Style::from_name(""), Style::Simple);
    }
}
