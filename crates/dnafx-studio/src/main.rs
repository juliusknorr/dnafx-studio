use dnafx::catalog::catalog;
use dnafx::preset::Preset;
use dnafx::usb::Pedal;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

/// LED colour per block, in signal-chain order.
const BLOCK_HUES: [u32; 9] = [
    0xf5b942, 0xf0743e, 0xe5484d, 0xa8763e, 0x8b8d98, 0x3fb8af, 0xa371f7, 0x4f8ef7, 0x5bc8e8,
];

struct Device {
    name: String,
    firmware: String,
}

struct Studio {
    presets: Vec<Preset>,
    selected: usize,
    block: usize,
    device: Option<Device>,
    status: SharedString,
    busy: bool,
    sliders: Vec<(usize, Entity<SliderState>)>,
    _slider_subs: Vec<Subscription>,
}

impl Studio {
    fn new(backup: Option<std::path::PathBuf>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            presets: Vec::new(),
            selected: 0,
            block: 2,
            device: None,
            status: "Looking for the pedal…".into(),
            busy: false,
            sliders: Vec::new(),
            _slider_subs: Vec::new(),
        };
        match backup {
            Some(path) => this.load_backup(&path),
            None => this.connect(cx),
        }
        this
    }

    fn load_backup(&mut self, path: &std::path::Path) {
        let result = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
            .and_then(|doc| dnafx::backup::presets(&doc));
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match result {
            Ok(presets) => {
                self.presets = presets;
                self.selected = 0;
                self.sliders.clear();
                self.status = format!("Editing {name} offline").into();
            }
            Err(e) => self.status = format!("Could not open {name}: {e}").into(),
        }
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = "Reading presets from the pedal…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut pedal = Pedal::open().map_err(|e| e.to_string())?;
            let id = pedal.identify().map_err(|e| e.to_string())?;
            let snap = pedal.read_presets().map_err(|e| e.to_string())?;
            let device = Device {
                name: id
                    .as_ref()
                    .map_or(pedal.product.clone(), |i| i.model.replace('_', " ")),
                firmware: id
                    .and_then(|i| i.versions.get(2).cloned())
                    .unwrap_or_default(),
            };
            Ok::<_, String>((device, snap.presets))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((device, presets)) => {
                        this.status = format!("{} presets loaded", presets.len()).into();
                        this.device = Some(device);
                        this.presets = presets;
                        this.selected = this.selected.min(this.presets.len().saturating_sub(1));
                        this.sliders.clear();
                    }
                    Err(e) => {
                        this.device = None;
                        this.status = format!("{e}. Open a backup to edit offline.").into();
                    }
                }
                cx.notify();
            })
        })
        .detach();
    }

    fn select_preset(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index;
        self.sliders.clear();
        if self.device.is_some() {
            let slot = self.presets[index].slot;
            cx.background_spawn(async move {
                if let Ok(pedal) = Pedal::open() {
                    let _ = pedal.select_preset(slot);
                }
            })
            .detach();
        }
        cx.notify();
    }

    fn select_block(&mut self, block: usize, cx: &mut Context<Self>) {
        self.block = block;
        self.sliders.clear();
        cx.notify();
    }

    fn preset_mut(&mut self) -> Option<&mut Preset> {
        self.presets.get_mut(self.selected)
    }

    fn step_effect(&mut self, delta: i32, cx: &mut Context<Self>) {
        let block = self.block;
        let count = catalog().blocks[block]
            .effects
            .iter()
            .filter(|e| !e.is_user_slot())
            .count() as i32;
        if let Some(p) = self.preset_mut() {
            let b = &mut p.blocks[block];
            b.effect = (b.effect as i32 + delta).rem_euclid(count) as u16;
        }
        self.sliders.clear();
        cx.notify();
    }

    fn toggle_block(&mut self, on: bool, cx: &mut Context<Self>) {
        let block = self.block;
        if let Some(p) = self.preset_mut() {
            p.blocks[block].on = on;
        }
        cx.notify();
    }

    fn open_backup(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open backup".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.load_backup(&path);
                cx.notify();
            });
        })
        .detach();
    }

    fn export_phb(&mut self, cx: &mut Context<Self>) {
        let Some(preset) = self.presets.get(self.selected).cloned() else {
            return;
        };
        let dir = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default()
            .join("Documents");
        let path = cx.prompt_for_new_path(&dir, Some(&format!("{}.phb", preset.name.trim())));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let json = serde_json::to_string_pretty(&preset.to_phb()).unwrap_or_default();
            let status = match std::fs::write(&path, json) {
                Ok(()) => format!("Exported {}", path.display()),
                Err(e) => format!("Export failed: {e}"),
            };
            let _ = this.update(cx, |this, cx| {
                this.status = status.into();
                cx.notify();
            });
        })
        .detach();
    }

    /// Slider states for the parameters of the selected block's effect.
    fn ensure_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sliders.is_empty() {
            return;
        }
        let Some(preset) = self.presets.get(self.selected) else {
            return;
        };
        let block = &preset.blocks[self.block];
        let Some(effect) = block.def(self.block).1 else {
            return;
        };
        let mut subs = Vec::new();
        let sliders = effect
            .params
            .iter()
            .map(|p| {
                let value = p.to_display(block.params[p.slot]) as f32;
                let (min, max) = (p.min as f32, p.max as f32);
                let state = cx.new(|_| {
                    SliderState::new()
                        .min(min)
                        .max(max)
                        .step(1.0)
                        .default_value(value)
                });
                let slot = p.slot;
                subs.push(cx.subscribe_in(
                    &state,
                    window,
                    move |this: &mut Self, _, event: &SliderEvent, _, cx| {
                        if let SliderEvent::Change(value) = event {
                            this.set_param(slot, value.start().round() as i32, cx);
                        }
                    },
                ));
                (slot, state)
            })
            .collect();
        self.sliders = sliders;
        self._slider_subs = subs;
    }

    fn set_param(&mut self, slot: usize, value: i32, cx: &mut Context<Self>) {
        let block = self.block;
        let Some(preset) = self.preset_mut() else {
            return;
        };
        let b = &mut preset.blocks[block];
        let Some(def) = b
            .def(block)
            .1
            .and_then(|e| e.params.iter().find(|d| d.slot == slot))
        else {
            return;
        };
        b.params[slot] = def.to_raw(value);
        cx.notify();
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let list: Vec<_> = self
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let selected = i == self.selected;
                h_flex()
                    .id(("preset", i))
                    .gap_3()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(theme.accent).text_color(theme.accent_foreground)
                    })
                    .hover(|d| d.bg(theme.secondary_hover))
                    .child(
                        div()
                            .w_8()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{:03}", p.slot)),
                    )
                    .child(div().flex_1().text_sm().truncate().child(p.name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_preset(i, cx)))
            })
            .collect();
        v_flex()
            .w(px(260.))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                v_flex()
                    .p_4()
                    .gap_1()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("dnafx studio"),
                    )
                    .child(div().text_xs().text_color(theme.muted_foreground).child(
                        match &self.device {
                            Some(d) => format!("● {} · firmware {}", d.name, d.firmware),
                            None => "○ No pedal connected".to_string(),
                        },
                    )),
            )
            .child(
                h_flex()
                    .px_4()
                    .pb_3()
                    .gap_2()
                    .child(
                        Button::new("refresh")
                            .small()
                            .label(if self.device.is_some() {
                                "Reload"
                            } else {
                                "Connect"
                            })
                            .loading(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.connect(cx))),
                    )
                    .child(
                        Button::new("open")
                            .small()
                            .ghost()
                            .label("Open backup…")
                            .on_click(cx.listener(|this, _, _, cx| this.open_backup(cx))),
                    ),
            )
            .child(
                div()
                    .id("preset-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .children(list),
            )
    }

    fn render_chain(&self, preset: &Preset, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tiles: Vec<_> = preset
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (def, effect) = b.def(i);
                let led: Hsla = rgb(BLOCK_HUES[i]).into();
                let selected = i == self.block;
                v_flex()
                    .id(("block", i))
                    .flex_1()
                    .min_w(px(84.))
                    .h(px(92.))
                    .p_2()
                    .gap_1()
                    .rounded_lg()
                    .border_1()
                    .cursor_pointer()
                    .border_color(if selected { led } else { theme.border })
                    .bg(if selected {
                        theme.secondary_active
                    } else {
                        theme.secondary
                    })
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .child(def.name.clone()),
                            )
                            .child(div().size_2().rounded_full().bg(if b.on {
                                led
                            } else {
                                theme.muted
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if b.on {
                                theme.foreground
                            } else {
                                theme.muted_foreground
                            })
                            .child(effect.map_or("?".to_string(), |e| e.name.clone())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.select_block(i, cx)))
            })
            .collect();
        h_flex().gap_2().children(tiles)
    }

    fn render_editor(&self, preset: &Preset, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let block = &preset.blocks[self.block];
        let (def, effect) = block.def(self.block);
        let led: Hsla = rgb(BLOCK_HUES[self.block]).into();
        let rows: Vec<_> = effect
            .map(|e| &e.params[..])
            .unwrap_or_default()
            .iter()
            .filter_map(|p| {
                let (_, state) = self.sliders.iter().find(|(slot, _)| *slot == p.slot)?;
                Some(
                    h_flex()
                        .gap_4()
                        .child(div().w(px(110.)).text_sm().child(p.name.clone()))
                        .child(div().flex_1().child(Slider::new(state)))
                        .child(
                            div()
                                .w(px(80.))
                                .text_sm()
                                .text_right()
                                .child(p.format(block.params[p.slot])),
                        ),
                )
            })
            .collect();
        v_flex()
            .gap_4()
            .p_5()
            .rounded_xl()
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_3()
                    .child(div().size_3().rounded_full().bg(led))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(def.name.clone()),
                    )
                    .child(
                        Button::new("prev-effect")
                            .small()
                            .ghost()
                            .label("‹")
                            .on_click(cx.listener(|this, _, _, cx| this.step_effect(-1, cx))),
                    )
                    .child(
                        div()
                            .min_w(px(180.))
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(effect.map_or("?".to_string(), |e| e.name.clone())),
                    )
                    .child(
                        Button::new("next-effect")
                            .small()
                            .ghost()
                            .label("›")
                            .on_click(cx.listener(|this, _, _, cx| this.step_effect(1, cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        Switch::new("block-on")
                            .checked(block.on)
                            .color(led)
                            .label(if block.on { "On" } else { "Off" })
                            .on_change(
                                cx.listener(|this, on: &bool, _, cx| this.toggle_block(*on, cx)),
                            ),
                    ),
            )
            .child(v_flex().gap_3().children(rows))
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_sliders(window, cx);
        let theme = cx.theme().clone();
        let main = match self.presets.get(self.selected).cloned() {
            None => v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .child(div().text_xl().child("No presets loaded"))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(self.status.clone()),
                )
                .into_any_element(),
            Some(preset) => v_flex()
                .flex_1()
                .h_full()
                .p_6()
                .gap_5()
                .child(
                    h_flex()
                        .gap_3()
                        .items_end()
                        .child(
                            div()
                                .text_3xl()
                                .text_color(theme.muted_foreground)
                                .child(format!("{:03}", preset.slot)),
                        )
                        .child(
                            div()
                                .text_3xl()
                                .font_weight(FontWeight::BOLD)
                                .child(preset.name.clone()),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("export")
                                .small()
                                .outline()
                                .label("Export .phb…")
                                .on_click(cx.listener(|this, _, _, cx| this.export_phb(cx))),
                        ),
                )
                .child(self.render_chain(&preset, cx))
                .child(self.render_editor(&preset, cx))
                .child(div().flex_1())
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.status.clone()),
                )
                .into_any_element(),
        };
        h_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.render_sidebar(cx))
            .child(main)
    }
}

fn main() {
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1180.), px(760.)), cx)),
            ..Default::default()
        };
        let backup = std::env::args_os().nth(1).map(Into::into);
        gpui_kit::open_window(options, cx, |_, cx| cx.new(|cx| Studio::new(backup, cx)))
            .detach_and_log_err(cx);
    });
}
