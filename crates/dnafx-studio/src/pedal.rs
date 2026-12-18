//! Chain blocks drawn as stompboxes, in the look picked in the advanced panel.

use crate::looks;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use gpui_kit::{black, white};

/// Pedals keep real proportions; the chain scrolls sideways when the window is narrower.
const WIDTH: f32 = 92.;
/// Amp head and cab width.
pub const RIG_WIDTH: f32 = 280.;
pub const HEIGHT: f32 = 156.;
const LED_ON: u32 = 0xff3b30;
const INK: u32 = 0x161616;
/// Chain positions of the amp and the speaker cabinet, fixed by the hardware.
pub const AMP_BLOCK: usize = 2;
const CAB_BLOCK: usize = 3;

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

    pub fn load() -> Self {
        crate::prefs::pick(&Self::ALL, Self::name, &crate::prefs::read("pedal-style"))
    }

    pub fn save(self) -> std::io::Result<()> {
        crate::prefs::write("pedal-style", self.name())
    }

    pub fn render(
        self,
        p: Pedal,
        on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        // ponytail: amp and cab always draw as gear, whatever the style; give them variants if styles diverge.
        match (p.index, self) {
            (AMP_BLOCK, _) => amp(p, on_footswitch),
            (CAB_BLOCK, _) => cab(p, on_footswitch),
            (_, Style::Simple) => simple(p, on_footswitch),
            (_, Style::Compact) => compact(p, on_footswitch),
        }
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
        .flex_none()
        .w(px(WIDTH))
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

/// Dark print on light bodies, light print on dark ones.
fn ink_on(body: Hsla) -> Hsla {
    if body.l < 0.4 {
        hsla(0., 0., 0.92, 1.)
    } else {
        rgb(INK).into()
    }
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
    let ink = ink_on(p.color);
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
    let ink = ink_on(p.color);
    let ridge = || {
        div()
            .w_3_4()
            .h(px(2.))
            .rounded_full()
            .bg(black().opacity(0.22))
    };
    let knobs = p.knobs.iter().take(3).map(|(name, fraction)| {
        v_flex()
            .items_center()
            .child(mini_knob(
                *fraction,
                20.,
                if p.color.l < 0.4 { 0xd8d8d8 } else { INK },
            ))
            .child(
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
                        .bg(rgb(INK))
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

/// Amp head: control panel in the model's colours with chicken-head knobs and pilot jewel over grille cloth.
fn amp(
    p: Pedal,
    on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let look = looks::gear(&p.effect);
    let knobs = p.knobs.iter().take(6).map(|(name, f)| {
        v_flex()
            .items_center()
            .child(mini_knob(*f, 18., look.knob))
            .child(
                div()
                    .text_size(px(7.))
                    .text_color(rgb(look.panel_ink))
                    .child(name.clone()),
            )
    });
    gear(&p, look)
        .h(px(104.))
        .child(
            h_flex()
                .w_full()
                .h(px(40.))
                .px_1()
                .gap_1()
                .rounded_sm()
                .bg(rgb(look.panel))
                .border_1()
                .border_color(black().opacity(0.35))
                .child(power_switch(p.index, p.on, on_footswitch))
                .child(h_flex().flex_1().justify_center().gap_1p5().children(knobs))
                .child(status_led(p.on)),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .w_full()
                .rounded_sm()
                .overflow_hidden()
                .child(grille(None, look))
                .child(logo(p.effect, true, look)),
        )
        .child(gear_label(p.kind, p.changed, look))
}

/// Speaker cabinet: grille cloth over a visible cone, logo plate and a bypass switch.
fn cab(
    p: Pedal,
    on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let look = looks::gear(&p.effect);
    let speakers = looks::speakers(&p.effect);
    gear(&p, look)
        .h(px(150.))
        .child(
            div()
                .relative()
                .flex_1()
                .w_full()
                .rounded_sm()
                .overflow_hidden()
                .child(grille(Some(speakers), look))
                .child(logo(p.effect, false, look)),
        )
        .child(
            h_flex()
                .w_full()
                .gap_1()
                .child(power_switch(p.index, p.on, on_footswitch))
                .child(div().flex_1().child(gear_label(p.kind, p.changed, look))),
        )
}

/// Tolex box with cream piping, full width of the rig stack; dims when bypassed.
fn gear(p: &Pedal, look: looks::Gear) -> Stateful<Div> {
    enclosure(p)
        .w(px(RIG_WIDTH))
        .bg(rgb(look.tolex))
        .p_1p5()
        .gap_1()
        .when(!p.selected, |d| {
            d.border_color(rgb(look.piping).opacity(0.6))
        })
        .when(!p.on, |d| d.opacity(0.55))
}

fn gear_label(kind: SharedString, changed: bool, look: looks::Gear) -> impl IntoElement {
    h_flex()
        .w_full()
        .justify_center()
        .gap_1()
        .child(
            div()
                .text_size(px(9.))
                .font_weight(FontWeight::BOLD)
                .text_color(ink_on(rgb(look.tolex).into()).opacity(0.7))
                .child(kind),
        )
        .child(changed_dot(changed))
}

/// Brand-style plate with the model name, at the top (amp) or bottom (cab) of the grille.
fn logo(name: SharedString, top: bool, look: looks::Gear) -> impl IntoElement {
    h_flex()
        .absolute()
        .left_0()
        .right_0()
        .when(top, |d| d.top_1())
        .when(!top, |d| d.bottom_1())
        .justify_center()
        .child(
            div()
                .max_w(relative(0.9))
                .px_1()
                .rounded_sm()
                .bg(black().opacity(0.55))
                .text_size(px(10.))
                .italic()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(look.piping))
                .truncate()
                .child(name),
        )
}

/// Small rocker switch; the gear's footswitch.
fn power_switch(
    index: usize,
    on: bool,
    on_footswitch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    footswitch(index, on_footswitch)
        .flex_none()
        .w(px(10.))
        .h(px(18.))
        .p(px(1.5))
        .flex()
        .flex_col()
        .when(on, |d| d.justify_start())
        .when(!on, |d| d.justify_end())
        .rounded_sm()
        .bg(rgb(INK))
        .border_1()
        .border_color(rgb(0x777777))
        .child(div().w_full().h(px(7.)).rounded_sm().bg(rgb(0xd8d8d8)))
}

/// Woven grille cloth, optionally with a (columns, rows) grid of speaker cones showing through.
fn grille(speakers: Option<(u8, u8)>, look: looks::Gear) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.paint_quad(fill(bounds, rgb(look.grille)));
            if let Some((cols, rows)) = speakers {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let (cw, ch) = (w / cols as f32, h / rows as f32);
                let r = cw.min(ch) / 2. - 4.;
                for n in 0..cols * rows {
                    let (col, row) = ((n % cols) as f32, (n / cols) as f32);
                    let c = bounds.origin + point(px(cw * (col + 0.5)), px(ch * (row + 0.5)));
                    for (k, shade) in [0.32, 0.18, 0.3, 0.12, 0.4].into_iter().enumerate() {
                        let rr = r * (1. - k as f32 * 0.19);
                        window.paint_quad(
                            fill(
                                Bounds::centered_at(c, size(px(2. * rr), px(2. * rr))),
                                black().opacity(shade),
                            )
                            .corner_radii(px(rr)),
                        );
                    }
                }
            }
            // ponytail: one stroked path of straight threads, a bitmap texture if it needs to look finer.
            let mut weave = PathBuilder::stroke(px(1.));
            let (o, sz) = (bounds.origin, bounds.size);
            let mut x = 1.5;
            while x < f32::from(sz.width) {
                weave.move_to(o + point(px(x), px(0.)));
                weave.line_to(o + point(px(x), sz.height));
                x += 3.;
            }
            let mut y = 1.5;
            while y < f32::from(sz.height) {
                weave.move_to(o + point(px(0.), px(y)));
                weave.line_to(o + point(sz.width, px(y)));
                y += 3.;
            }
            if let Ok(path) = weave.build() {
                window.paint_path(path, Hsla::from(rgb(look.weave)).opacity(0.35));
            }
        },
    )
    .size_full()
}

/// Small knob with a pointer that contrasts with its cap.
fn mini_knob(fraction: f32, diameter: f32, cap: u32) -> impl IntoElement {
    let cap: Hsla = rgb(cap).into();
    let pointer_color = if cap.l < 0.5 { white() } else { black() };
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let c = bounds.center();
            let r = f32::from(bounds.size.width.min(bounds.size.height)) / 2.;
            window.paint_quad(fill(bounds, rgb(0x3a3a3a)).corner_radii(px(r)));
            window.paint_quad(
                fill(
                    Bounds::centered_at(c, size(px(2. * r - 4.), px(2. * r - 4.))),
                    cap,
                )
                .corner_radii(px(r - 2.)),
            );
            let a = crate::knob::START + crate::knob::SWEEP * fraction.clamp(0., 1.);
            let mut pointer = PathBuilder::stroke(px(1.5));
            pointer.move_to(c + point(px(0.3 * r * a.cos()), px(0.3 * r * a.sin())));
            pointer.line_to(c + point(px((r - 2.) * a.cos()), px((r - 2.) * a.sin())));
            if let Ok(path) = pointer.build() {
                window.paint_path(path, pointer_color);
            }
        },
    )
    .size(px(diameter))
}
