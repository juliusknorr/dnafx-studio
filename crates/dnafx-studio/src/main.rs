use dnafx::catalog::catalog;
use dnafx::preset::Preset;
use dnafx::protocol::{self, Event, USER_SLOTS};
use dnafx::usb::{Session, SessionEvent};
use futures::StreamExt;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::borrow::Cow;

gpui_kit::assets::icon_assets!(
    AppIcons,
    [
        Wand,
        Flame,
        Zap,
        Speaker,
        VolumeX,
        SlidersHorizontal,
        AudioWaveform,
        Repeat,
        Sparkles,
        Guitar,
        Usb,
        FolderOpen,
        Download,
        Save,
        RefreshCw,
        Cable
    ]
);

/// The component icons plus the ones this app uses.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match AppIcons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(AppIcons.list(path)?);
        Ok(paths)
    }
}

/// LED colour and icon per block, in signal-chain order.
const BLOCK_HUES: [u32; 9] = [
    0xf5b942, 0xf0743e, 0xe5484d, 0xc8915a, 0x9ca3af, 0x3fb8af, 0xa371f7, 0x4f8ef7, 0x5bc8e8,
];
const BLOCK_ICONS: [&str; 9] = [
    "icons/wand.svg",
    "icons/flame.svg",
    "icons/zap.svg",
    "icons/speaker.svg",
    "icons/volume-x.svg",
    "icons/sliders-horizontal.svg",
    "icons/audio-waveform.svg",
    "icons/repeat.svg",
    "icons/sparkles.svg",
];
const LCD_BG: u32 = 0x0d120c;
const LCD_TEXT: u32 = 0xffb347;

fn led(block: usize) -> Hsla {
    rgb(BLOCK_HUES[block]).into()
}

fn glow(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color.opacity(0.7),
        offset: point(px(0.), px(0.)),
        blur_radius: px(8.),
        spread_radius: px(1.),
        inset: false,
    }]
}

fn icon(path: &'static str) -> Icon {
    Icon::empty().path(path)
}

struct Device {
    name: String,
    firmware: String,
}

/// Which preset/block/effect the editor widgets were built for.
type EditorKey = (usize, usize, u16);

struct Studio {
    /// What the app shows and edits, including unsaved changes.
    presets: Vec<Preset>,
    /// What is stored on the pedal (or in the opened backup).
    stored: Vec<Preset>,
    selected: usize,
    block: usize,
    session: Option<Session>,
    device: Option<Device>,
    status: SharedString,
    busy: bool,
    filter: String,
    search: Entity<InputState>,
    editor_key: Option<EditorKey>,
    sliders: Vec<(usize, Entity<SliderState>)>,
    effect_select: Option<Entity<SelectState<Vec<SharedString>>>>,
    _editor_subs: Vec<Subscription>,
    _search_sub: Subscription,
}

impl Studio {
    fn new(
        backup: Option<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search presets"));
        let search_sub =
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.filter = state.read(cx).value().to_lowercase();
                    cx.notify();
                }
            });
        let mut this = Self {
            presets: Vec::new(),
            stored: Vec::new(),
            selected: 0,
            block: 2,
            session: None,
            device: None,
            status: "Looking for the pedal…".into(),
            busy: false,
            filter: String::new(),
            search,
            editor_key: None,
            sliders: Vec::new(),
            effect_select: None,
            _editor_subs: Vec::new(),
            _search_sub: search_sub,
        };
        match backup {
            Some(path) => this.load_backup(&path),
            None => this.connect(cx),
        }
        this
    }

    // ---- pedal connection ----

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = "Reading presets from the pedal…".into();
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        self.session = Some(Session::start(move |event| {
            let _ = tx.unbounded_send(event);
        }));
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                if this
                    .update(cx, |this, cx| this.on_session_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn send(&self, msg: dnafx::frame::Message) {
        if let Some(session) = &self.session {
            session.send(msg);
        }
    }

    fn on_session_event(&mut self, event: SessionEvent, cx: &mut Context<Self>) {
        match event {
            SessionEvent::Connected {
                identity,
                product,
                presets,
            } => {
                self.busy = false;
                self.device = Some(Device {
                    name: identity
                        .as_ref()
                        .map_or(product, |i| i.model.replace('_', " ")),
                    firmware: identity
                        .and_then(|i| i.versions.get(2).cloned())
                        .unwrap_or_default(),
                });
                self.status = format!("{} presets loaded", presets.len()).into();
                self.stored = presets.clone();
                self.presets = presets;
                self.send(protocol::get_current());
            }
            SessionEvent::Failed(e) => {
                self.busy = false;
                self.session = None;
                self.device = None;
                self.status = format!("{e}. Open a backup to edit offline.").into();
            }
            SessionEvent::Pedal(Event::Current(current)) => {
                if let Some(i) = self.index_of(current.slot) {
                    self.selected = i;
                    self.presets[i].blocks = current.blocks;
                    self.presets[i].exp = current.exp;
                }
            }
            SessionEvent::Pedal(Event::PresetSelected(slot)) => {
                if let Some(i) = self.index_of(slot) {
                    self.revert(self.selected);
                    self.selected = i;
                }
            }
            SessionEvent::Pedal(Event::BlockChanged { index, block }) => {
                if let Some(p) = self.presets.get_mut(self.selected) {
                    p.blocks[index] = block;
                    self.block = index;
                }
            }
            SessionEvent::Pedal(Event::WriteOk) => {
                if let Some(p) = self.presets.get(self.selected) {
                    self.stored[self.selected] = p.clone();
                    self.status = format!("Saved P{:03} {}", p.slot, p.name).into();
                }
            }
            SessionEvent::Pedal(_) => return,
        }
        self.editor_key = None;
        cx.notify();
    }

    fn index_of(&self, slot: u8) -> Option<usize> {
        self.presets.iter().position(|p| p.slot == slot)
    }

    /// The pedal drops unsaved edits when switching presets; so does the app.
    fn revert(&mut self, index: usize) {
        if let (Some(p), Some(s)) = (self.presets.get_mut(index), self.stored.get(index)) {
            *p = s.clone();
        }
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
                self.session = None;
                self.device = None;
                self.stored = presets.clone();
                self.presets = presets;
                self.selected = 0;
                self.editor_key = None;
                self.status = format!("Editing {name} offline").into();
            }
            Err(e) => self.status = format!("Could not open {name}: {e}").into(),
        }
    }

    // ---- user actions ----

    fn select_preset(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.selected {
            self.revert(self.selected);
        }
        self.selected = index;
        self.editor_key = None;
        self.send(protocol::select_preset(self.presets[index].slot));
        cx.notify();
    }

    fn select_block(&mut self, block: usize, cx: &mut Context<Self>) {
        self.block = block;
        self.editor_key = None;
        self.send(protocol::show_page(protocol::block_page(block)));
        cx.notify();
    }

    /// Applies an edit to the selected block and sends it to the pedal live.
    fn edit_block(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut dnafx::preset::Block)) {
        let index = self.block;
        let Some(p) = self.presets.get_mut(self.selected) else {
            return;
        };
        f(&mut p.blocks[index]);
        let msg = protocol::set_block(index, &p.blocks[index]);
        self.send(msg);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.presets.get(self.selected) else {
            return;
        };
        match protocol::write_preset(p) {
            Ok(msg) if self.session.is_some() => {
                self.status = format!("Saving P{:03}…", p.slot).into();
                self.send(msg);
            }
            Ok(_) => self.status = "Connect the pedal to save".into(),
            Err(e) => self.status = e.to_string().into(),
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

    // ---- editor widgets ----

    /// (Re)builds the effect picker and parameter sliders when the shown block changes.
    fn ensure_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preset) = self.presets.get(self.selected) else {
            return;
        };
        let block = preset.blocks[self.block].clone();
        let key = (self.selected, self.block, block.effect);
        if self.editor_key == Some(key) {
            return;
        }
        self.editor_key = Some(key);
        let def = &catalog().blocks[self.block];
        let mut subs = Vec::new();

        let names: Vec<SharedString> = def
            .effects
            .iter()
            .filter(|e| !e.is_user_slot())
            .map(|e| e.name.clone().into())
            .collect();
        let current = Some(IndexPath::new(block.effect as usize));
        let select = cx.new(|cx| SelectState::new(names.clone(), current, window, cx));
        subs.push(cx.subscribe_in(
            &select,
            window,
            move |this, _, event: &SelectEvent<Vec<SharedString>>, _, cx| {
                let SelectEvent::Confirm(Some(name)) = event else {
                    return;
                };
                if let Some(id) = names.iter().position(|n| n == name) {
                    this.edit_block(cx, |b| b.effect = id as u16);
                }
            },
        ));
        self.effect_select = Some(select);

        self.sliders = def
            .effect(block.effect)
            .map(|e| &e.params[..])
            .unwrap_or_default()
            .iter()
            .map(|p| {
                let value = p.to_display(block.params[p.slot]) as f32;
                let (min, max, slot) = (p.min as f32, p.max as f32, p.slot);
                let state = cx.new(|_| {
                    SliderState::new()
                        .min(min)
                        .max(max)
                        .step(1.0)
                        .default_value(value)
                });
                subs.push(cx.subscribe_in(
                    &state,
                    window,
                    move |this, _, event: &SliderEvent, _, cx| {
                        if let SliderEvent::Change(v) = event {
                            let block = this.block;
                            let Some(def) = this.presets[this.selected].blocks[block]
                                .def(block)
                                .1
                                .and_then(|e| e.params.iter().find(|d| d.slot == slot))
                            else {
                                return;
                            };
                            let raw = def.to_raw(v.start().round() as i32);
                            if this.presets[this.selected].blocks[block].params[slot] != raw {
                                this.edit_block(cx, |b| b.params[slot] = raw);
                            }
                        }
                    },
                ));
                (slot, state)
            })
            .collect();
        self._editor_subs = subs;
    }

    // ---- rendering ----

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let list: Vec<_> = self
            .presets
            .iter()
            .enumerate()
            .filter(|(_, p)| self.filter.is_empty() || p.name.to_lowercase().contains(&self.filter))
            .map(|(i, p)| {
                let selected = i == self.selected;
                let dirty = self.stored.get(i) != Some(p);
                let amp = p.blocks[2]
                    .def(2)
                    .1
                    .map_or(String::new(), |e| e.name.clone());
                h_flex()
                    .id(("preset", i))
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(theme.accent).text_color(theme.accent_foreground)
                    })
                    .when(!selected, |d| d.hover(|d| d.bg(theme.secondary_hover)))
                    .child(
                        div()
                            .w_7()
                            .text_xs()
                            .font_family("Menlo")
                            .text_color(theme.muted_foreground)
                            .child(format!("{:03}", p.slot)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .overflow_hidden()
                            .child(div().text_sm().truncate().child(p.name.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .truncate()
                                    .text_color(theme.muted_foreground)
                                    .child(amp),
                            ),
                    )
                    .when(dirty, |d| {
                        d.child(div().size_1p5().rounded_full().bg(rgb(LCD_TEXT)))
                    })
                    .when(USER_SLOTS.contains(&p.slot), |d| {
                        d.child(
                            div()
                                .px_1()
                                .rounded_sm()
                                .text_xs()
                                .bg(theme.secondary)
                                .text_color(theme.muted_foreground)
                                .child("USER"),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.select_preset(i, cx)))
            })
            .collect();
        v_flex()
            .w(px(272.))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .p_4()
                    .gap_3()
                    .child(
                        div()
                            .size_9()
                            .rounded_lg()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(LCD_BG))
                            .child(icon("icons/guitar.svg").text_color(rgb(LCD_TEXT))),
                    )
                    .child(
                        v_flex()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("dnafx studio"),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                match &self.device {
                                    Some(d) => format!("{} · {}", d.name, d.firmware),
                                    None => "offline".to_string(),
                                },
                            )),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .pb_2()
                    .child(Input::new(&self.search).small().cleanable(true)),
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
            .child(
                h_flex()
                    .p_3()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("connect")
                            .small()
                            .flex_1()
                            .icon(icon(if self.device.is_some() {
                                "icons/refresh-cw.svg"
                            } else {
                                "icons/usb.svg"
                            }))
                            .label(if self.device.is_some() {
                                "Reload"
                            } else {
                                "Connect"
                            })
                            .loading(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.session = None;
                                this.connect(cx)
                            })),
                    )
                    .child(
                        Button::new("open")
                            .small()
                            .ghost()
                            .icon(icon("icons/folder-open.svg"))
                            .label("Backup")
                            .on_click(cx.listener(|this, _, _, cx| this.open_backup(cx))),
                    ),
            )
    }

    fn render_lcd(&self, preset: &Preset, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let lcd: Hsla = rgb(LCD_TEXT).into();
        let dirty = self.stored.get(self.selected) != Some(preset);
        let can_save = USER_SLOTS.contains(&preset.slot) && self.session.is_some();
        h_flex()
            .gap_5()
            .px_6()
            .py_4()
            .rounded_xl()
            .bg(rgb(LCD_BG))
            .border_1()
            .border_color(lcd.opacity(0.25))
            .shadow(vec![BoxShadow {
                color: lcd.opacity(0.12),
                offset: point(px(0.), px(0.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            }])
            .child(
                div()
                    .font_family("Menlo")
                    .text_size(px(44.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(lcd)
                    .child(format!("{:03}", preset.slot)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_2xl()
                            .text_color(lcd)
                            .child(preset.name.to_uppercase()),
                    )
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_xs()
                            .text_color(lcd.opacity(0.6))
                            .child(if dirty {
                                "EDITED · NOT SAVED"
                            } else if USER_SLOTS.contains(&preset.slot) {
                                "USER PRESET"
                            } else {
                                "FACTORY PRESET"
                            }),
                    ),
            )
            .child(
                Button::new("export")
                    .small()
                    .ghost()
                    .icon(icon("icons/download.svg"))
                    .label("Export .phb")
                    .text_color(theme.foreground)
                    .on_click(cx.listener(|this, _, _, cx| this.export_phb(cx))),
            )
            .child(
                Button::new("save")
                    .small()
                    .primary()
                    .icon(icon("icons/save.svg"))
                    .label("Save")
                    .disabled(!(dirty && can_save))
                    .tooltip(if USER_SLOTS.contains(&preset.slot) {
                        "Write this preset to the pedal"
                    } else {
                        "Factory presets (P001-P150) are never overwritten"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            )
    }

    fn render_chain(&self, preset: &Preset, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let jack = |label: &'static str| {
            v_flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .size_4()
                        .rounded_full()
                        .border_2()
                        .border_color(theme.muted_foreground)
                        .bg(theme.background),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(label),
                )
        };
        let cable = || div().w_3().h(px(2.)).bg(theme.border);
        let mut row = h_flex().items_center().child(jack("IN")).child(cable());
        for (i, b) in preset.blocks.iter().enumerate() {
            let (def, effect) = b.def(i);
            let color = led(i);
            let selected = i == self.block;
            row = row
                .child(
                    v_flex()
                        .id(("block", i))
                        .flex_1()
                        .min_w(px(78.))
                        .h(px(104.))
                        .p_2()
                        .gap_1()
                        .rounded_lg()
                        .border_1()
                        .cursor_pointer()
                        .border_color(if selected { color } else { theme.border })
                        .bg(if selected {
                            color.opacity(0.14)
                        } else {
                            theme.secondary
                        })
                        .when(!b.on, |d| d.opacity(0.7))
                        .hover(|d| d.border_color(color.opacity(0.6)))
                        .child(
                            h_flex()
                                .justify_between()
                                .child(icon(BLOCK_ICONS[i]).small().text_color(if b.on {
                                    color
                                } else {
                                    theme.muted_foreground
                                }))
                                .child(
                                    div()
                                        .size_2()
                                        .rounded_full()
                                        .bg(if b.on { color } else { theme.muted })
                                        .when(b.on, |d| d.shadow(glow(color))),
                                ),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.muted_foreground)
                                .child(def.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .truncate()
                                .text_color(if b.on {
                                    theme.foreground
                                } else {
                                    theme.muted_foreground
                                })
                                .child(effect.map_or("?".to_string(), |e| e.name.clone())),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.select_block(i, cx))),
                )
                .child(cable());
        }
        row.child(jack("OUT"))
    }

    fn render_editor(&self, preset: &Preset, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let block = &preset.blocks[self.block];
        let (def, effect) = block.def(self.block);
        let color = led(self.block);
        let rows: Vec<_> = effect
            .map(|e| &e.params[..])
            .unwrap_or_default()
            .iter()
            .filter_map(|p| {
                let (_, state) = self.sliders.iter().find(|(slot, _)| *slot == p.slot)?;
                Some(
                    h_flex()
                        .gap_4()
                        .child(
                            div()
                                .w(px(96.))
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(p.name.clone()),
                        )
                        .child(div().flex_1().child(Slider::new(state)))
                        .child(
                            div()
                                .w(px(84.))
                                .py_0p5()
                                .rounded_md()
                                .bg(theme.secondary)
                                .text_sm()
                                .font_family("Menlo")
                                .text_center()
                                .child(p.format(block.params[p.slot])),
                        ),
                )
            })
            .collect();
        v_flex()
            .gap_5()
            .p_5()
            .rounded_xl()
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary.opacity(0.4))
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .size_9()
                            .rounded_lg()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(color.opacity(0.15))
                            .child(icon(BLOCK_ICONS[self.block]).text_color(color)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.muted_foreground)
                            .child(def.name.clone()),
                    )
                    .child(
                        div().w(px(240.)).children(
                            self.effect_select
                                .as_ref()
                                .map(|s| Select::new(s).small().menu_max_h(px(360.))),
                        ),
                    )
                    .child(div().flex_1())
                    .child(
                        Switch::new("block-on")
                            .checked(block.on)
                            .color(color)
                            .label(if block.on { "On" } else { "Off" })
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                let on = *on;
                                this.edit_block(cx, |b| b.on = on);
                            })),
                    ),
            )
            .child(v_flex().gap_3().children(rows))
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_editor(window, cx);
        let theme = cx.theme().clone();
        let main = match self.presets.get(self.selected).cloned() {
            None => v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    icon("icons/cable.svg")
                        .large()
                        .text_color(theme.muted_foreground),
                )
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
                .child(self.render_lcd(&preset, cx))
                .child(self.render_chain(&preset, cx))
                .child(self.render_editor(&preset, cx))
                .child(div().flex_1())
                .child(
                    h_flex()
                        .gap_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(
                            icon(if self.session.is_some() {
                                "icons/usb.svg"
                            } else {
                                "icons/cable.svg"
                            })
                            .xsmall(),
                        )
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
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1240.), px(800.)), cx)),
            titlebar: Some(TitlebarOptions {
                title: Some("dnafx studio".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let backup = std::env::args_os().nth(1).map(Into::into);
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Studio::new(backup, window, cx))
        })
        .detach_and_log_err(cx);
    });
}
