mod history;
mod irsource;
mod knob;
mod library;
mod looks;
mod macamp;
mod monitor;
mod pedal;
mod prefs;
mod setlist;
mod shortcuts;
mod tuner;
mod viz;

use dnafx::catalog::{ParamDef, catalog};
use dnafx::preset::{Block, Preset};
use dnafx::protocol::{self, Event, USER_SLOTS, screen};
use dnafx::usb::{Session, SessionEvent};
use futures::StreamExt;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use history::History;
use knob::{KnobDrag, NoPreview};
use setlist::Setlist;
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
        Upload,
        Save,
        RefreshCw,
        Cable,
        Undo2,
        Redo2,
        RotateCcw,
        ListPlus,
        ListMinus,
        Gauge,
        Play,
        ExternalLink,
        X
    ]
);

actions!(
    studio,
    [
        Undo,
        Redo,
        NextPreset,
        PrevPreset,
        NextInSetlist,
        PrevInSetlist,
        ToggleTuner,
        CloseOverlay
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
/// Pixels of vertical drag for a full knob turn.
const KNOB_TRAVEL: f32 = 180.;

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

const TOOLBAR_HEIGHT: f32 = 52.;

/// LCD amber for the display, edits and readouts, darker on light backgrounds.
fn amber(theme: &Theme) -> Hsla {
    rgb(if theme.is_dark() { LCD_TEXT } else { 0xc2410c }).into()
}

/// LCD backlight: near black when dark, warm cream when light.
fn lcd_bg(theme: &Theme) -> Hsla {
    rgb(if theme.is_dark() { LCD_BG } else { 0xfbf1df }).into()
}
const SIDEBAR_WIDTH: f32 = 248.;
const ADVANCED_WIDTH: f32 = 280.;

/// Level bar for a peak in dBFS: green, amber above -12, red above -3.
fn meter_bar(label: Option<&'static str>, db: f32, width: f32) -> impl IntoElement {
    let color = if db < -12. {
        rgb(0x4ade80)
    } else if db < -3. {
        rgb(0xfbbf24)
    } else {
        rgb(0xef4444)
    };
    h_flex()
        .gap_2()
        .children(label.map(|l| div().w_3().text_xs().child(l)))
        .child(
            div()
                .w(px(width))
                .h(px(5.))
                .rounded_full()
                .bg(hsla(0., 0., 0.5, 0.25))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(color)
                        .w(relative(((db + 60.) / 60.).clamp(0., 1.))),
                ),
        )
}

fn icon(path: &'static str) -> Icon {
    Icon::empty().path(path)
}

fn slot_label(p: &Preset) -> SharedString {
    format!("P{:03} {}", p.slot, p.name).into()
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
    /// Preset sent to the pedal, waiting for its write confirmation.
    pending_write: Option<Preset>,
    filter: String,
    search: Entity<InputState>,
    name: Entity<InputState>,
    save_target: Entity<SelectState<Vec<SharedString>>>,
    effect_select: Option<Entity<SelectState<Vec<SharedString>>>>,
    editor_key: Option<EditorKey>,
    /// Knob being dragged: slot, pointer y and value when the drag started.
    knob_drag: Option<(usize, Pixels, i32)>,
    _subs: Vec<Subscription>,
    _effect_sub: Option<Subscription>,
    /// Undo history of the selected preset, keyed by its slot.
    history: (u8, History<Preset>),
    setlist: Setlist,
    focus: FocusHandle,
    monitor: Option<monitor::Monitor>,
    _meter_task: Option<Task<()>>,
    monitor_gain: f32,
    visuals: bool,
    viz: viz::Viz,
    advanced: bool,
    monitor_buffer: u32,
    tab: Tab,
    library_dir: std::path::PathBuf,
    /// None until the library tab is first opened.
    library: Option<Vec<library::Item>>,
    pedal_style: pedal::Style,
    appearance: prefs::Appearance,
    /// Displayed peak per channel in dBFS, with decay.
    meter: [f32; 2],
    tuner: Option<TunerView>,
    shortcuts_open: bool,
    quitting: bool,
    /// Custom CAB IRs (name, samples) per slot; None until the IRs tab is first opened.
    irs: Option<Vec<(String, Vec<i32>)>>,
    /// A pedal job (IR read, upload, delete) is running.
    ir_busy: bool,
    /// Downloaded IR files to try, newest pack first.
    ir_tries: Vec<std::path::PathBuf>,
    /// The file now in the scratch slot.
    ir_trying: Option<std::path::PathBuf>,
    /// Mac amp (NAM) shared with the monitor's audio thread.
    rig: std::sync::Arc<macamp::Rig>,
    nam_models: Vec<std::path::PathBuf>,
    nam: Option<NamInfo>,
    nam_cab: Option<std::path::PathBuf>,
    nam_gains: [f32; 2],
    /// Tuner reference pitch in Hz.
    a4: f32,
    /// Index into [`tuner::TUNINGS`].
    tuning: usize,
}

/// Custom IR slot that Try overwrites without asking.
const SCRATCH_SLOT: u8 = 10;
/// The CAB block, and its effect id just before custom IR slot 1.
const CAB_BLOCK: usize = 3;
const CAB_USER_BASE: u16 = 25;

/// Where unpacked IR archives go.
fn ir_cache() -> std::path::PathBuf {
    setlist::home().join("Library/Caches/dnafx-studio/irs")
}

/// What the sidebar lists.
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Pedal,
    Library,
    Irs,
    Amp,
}

/// The model running in the Mac amp.
struct NamInfo {
    path: std::path::PathBuf,
    name: String,
    detail: String,
    rate: f64,
    includes_cab: bool,
}

/// The open tuner: smoothed pitch and what to undo on close.
struct TunerView {
    hz: Option<f32>,
    misses: u32,
    started_monitor: bool,
    from_pedal: bool,
}

impl Studio {
    fn new(
        backup: Option<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search presets"));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Preset name"));
        let save_target =
            cx.new(|cx| SelectState::new(Vec::<SharedString>::new(), None, window, cx));
        let subs = vec![
            cx.observe_window_appearance(window, |this, window, cx| {
                this.apply_appearance(window, cx)
            }),
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.filter = state.read(cx).value().to_lowercase();
                    cx.notify();
                }
            }),
            cx.subscribe_in(&name, window, |this, state, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    let value: String = state
                        .read(cx)
                        .value()
                        .chars()
                        .filter(|c| c.is_ascii() && !c.is_control())
                        .take(14)
                        .collect();
                    if let Some(p) = this.presets.get_mut(this.selected)
                        && p.name != value
                    {
                        p.name = value;
                        cx.notify();
                    }
                }
            }),
        ];
        let mut this = Self {
            presets: Vec::new(),
            stored: Vec::new(),
            selected: 0,
            block: 2,
            session: None,
            device: None,
            status: "Looking for the pedal…".into(),
            busy: false,
            pending_write: None,
            filter: String::new(),
            search,
            name,
            save_target,
            effect_select: None,
            editor_key: None,
            knob_drag: None,
            _subs: subs,
            _effect_sub: None,
            history: (0, History::default()),
            setlist: Setlist::load(),
            focus: cx.focus_handle(),
            monitor: None,
            _meter_task: None,
            monitor_gain: 0.,
            visuals: true,
            viz: viz::Viz::default(),
            advanced: false,
            monitor_buffer: 64,
            tab: Tab::Pedal,
            library_dir: library::dir(),
            library: None,
            pedal_style: pedal::Style::load(),
            appearance: prefs::Appearance::load(),
            meter: [-60.; 2],
            tuner: None,
            shortcuts_open: false,
            quitting: false,
            irs: None,
            ir_busy: false,
            ir_tries: Vec::new(),
            ir_trying: None,
            rig: Default::default(),
            nam_models: Vec::new(),
            nam: None,
            nam_cab: None,
            nam_gains: [0., 0.],
            a4: 440.,
            tuning: 0,
        };
        match backup {
            Some(path) => this.load_backup(&path),
            None => this.connect(cx),
        }
        this.apply_appearance(window, cx);
        this.focus.focus(window, cx);
        this
    }

    fn apply_appearance(&self, window: &mut Window, cx: &mut App) {
        let mode = match self.appearance {
            prefs::Appearance::System => window.appearance().into(),
            prefs::Appearance::Light => ThemeMode::Light,
            prefs::Appearance::Dark => ThemeMode::Dark,
        };
        if cx.theme().mode != mode {
            Theme::change(mode, Some(window), cx);
        }
    }

    fn set_appearance(
        &mut self,
        appearance: prefs::Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.appearance = appearance;
        if let Err(e) = appearance.save() {
            self.status = format!("Could not save the appearance: {e}").into();
        }
        self.apply_appearance(window, cx);
        cx.notify();
    }

    // ---- monitor ----

    fn toggle_monitor(&mut self, cx: &mut Context<Self>) {
        if self.monitor.is_some() {
            if self.rig.is_on() {
                self.set_mac_amp(false, cx);
            }
            self.monitor = None;
            self._meter_task = None;
            self.meter = [-60.; 2];
            cx.notify();
            return;
        }
        match monitor::Monitor::start(self.monitor_gain, self.monitor_buffer, self.rig.clone()) {
            Ok(m) => {
                self.monitor = Some(m);
                self.apply_cab(cx);
            }
            Err(e) => {
                self.status = e.into();
                cx.notify();
                return;
            }
        }
        self._meter_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(33))
                    .await;
                let running = this.update(cx, |this, cx| {
                    let Some(m) = &this.monitor else { return false };
                    for (shown, peak) in this.meter.iter_mut().zip(m.shared.take_peaks()) {
                        *shown = monitor::to_db(peak).max(*shown - 1.5);
                    }
                    let scope = m.shared.scope();
                    if let Some(t) = this.tuner.as_mut() {
                        t.listen(tuner::pitch(&scope, m.rate));
                    }
                    if this.visuals {
                        let peak = this.meter[0].max(this.meter[1]);
                        this.viz.update(scope, m.rate, peak);
                    }
                    cx.notify();
                    true
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    /// Opens the tuner, starting the monitor if needed and muting it while tuning.
    fn open_tuner(&mut self, from_pedal: bool, cx: &mut Context<Self>) {
        if self.tuner.is_some() {
            return;
        }
        let started_monitor = self.monitor.is_none();
        if started_monitor {
            self.toggle_monitor(cx);
        }
        let Some(m) = &self.monitor else { return };
        m.shared.set_gain_db(f32::NEG_INFINITY);
        self.tuner = Some(TunerView {
            hz: None,
            misses: 0,
            started_monitor,
            from_pedal,
        });
        cx.notify();
    }

    fn toggle_tuner(&mut self, cx: &mut Context<Self>) {
        if self.tuner.is_some() {
            self.close_tuner(cx);
        } else {
            self.open_tuner(false, cx);
        }
    }

    /// Quits; with the Mac amp on, first turns the pedal's AMP and CAB back on.
    fn quit(&mut self, cx: &mut Context<Self>) {
        if self.quitting {
            return;
        }
        if !self.rig.is_on() {
            cx.quit();
            return;
        }
        self.quitting = true;
        self.set_mac_amp(false, cx);
        // Time for the session thread to send the blocks before the process ends.
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    fn render_shortcuts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let list = shortcuts::all();
        let group = |name: &'static str| {
            v_flex()
                .gap_1()
                .min_w(px(220.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(muted)
                        .child(name.to_uppercase()),
                )
                .children(list.iter().filter(|s| s.menu == name).map(|s| {
                    h_flex()
                        .gap_4()
                        .justify_between()
                        .text_sm()
                        .child(s.label.clone())
                        .child(
                            div()
                                .font_family("Menlo")
                                .text_color(rgb(LCD_TEXT))
                                .child(shortcuts::glyphs(s.keys)),
                        )
                }))
        };
        v_flex()
            .id("shortcuts")
            .occlude()
            .p_6()
            .gap_4()
            .rounded_xl()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::BOLD)
                            .child("Keyboard shortcuts"),
                    )
                    .child(
                        Button::new("shortcuts-close")
                            .xsmall()
                            .ghost()
                            .icon(icon("icons/x.svg"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.shortcuts_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_8()
                    .items_start()
                    .child(
                        v_flex()
                            .gap_4()
                            .child(group("File"))
                            .child(group("Edit"))
                            .child(group("View")),
                    )
                    .child(group("Pedal")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("Arrows and 1-9 work while no text field has focus. Esc closes this."),
            )
    }

    fn close_tuner(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.tuner.take() else { return };
        if t.started_monitor {
            if self.monitor.is_some() {
                self.toggle_monitor(cx);
            }
        } else if let Some(m) = &self.monitor {
            m.shared.set_gain_db(self.monitor_gain);
        }
        cx.notify();
    }

    fn render_tuner(&self, t: &TunerView, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let tuning = &tuner::TUNINGS[self.tuning];
        let reading = t.hz.map(|hz| {
            let (note, cents) = tuner::nearest(hz, self.a4);
            (hz, note, cents, tuner::nearest_string(hz, self.a4, tuning))
        });
        let cents = reading.map_or(0., |r| r.2);
        let color = match cents.abs() {
            c if c < 3. => rgb(0x3fb950),
            c if c < 15. => rgb(LCD_TEXT),
            _ => rgb(0xe5484d),
        };
        const NEEDLE: f32 = 360.;
        let needle = div()
            .relative()
            .w(px(NEEDLE))
            .h(px(40.))
            .children((0..=10).map(|i| {
                let center = i == 5;
                div()
                    .absolute()
                    .left(px(i as f32 * NEEDLE / 10. - 1.))
                    .top(px(if center { 0. } else { 12. }))
                    .w(px(2.))
                    .h(px(if center { 40. } else { 16. }))
                    .bg(muted.opacity(if center { 0.9 } else { 0.4 }))
            }))
            .when(reading.is_some(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px((cents + 50.) / 100. * NEEDLE - 3.))
                        .w(px(6.))
                        .h(px(40.))
                        .rounded_sm()
                        .bg(color),
                )
            });
        let detail = match reading {
            Some((hz, _, _, (string, off))) => format!(
                "{hz:.1} Hz · string {} ({}) {off:+.0}¢",
                6 - string,
                tuner::name(tuning.strings[string])
            ),
            None => "Play a string".into(),
        };
        v_flex()
            .id("tuner")
            .occlude()
            .w(px(440.))
            .p_6()
            .gap_4()
            .items_center()
            .rounded_xl()
            .bg(rgb(LCD_BG))
            .text_color(rgb(LCD_TEXT))
            .child(
                h_flex()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .child("Tuner"),
                    )
                    .child(
                        Button::new("tuner-close")
                            .xsmall()
                            .ghost()
                            .icon(icon("icons/x.svg"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_tuner(cx))),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().size_3().rounded_full().bg(
                        if reading.is_some() && cents.abs() < 3. {
                            rgb(0x3fb950)
                        } else {
                            rgb(0x2a3328)
                        },
                    ))
                    .child(
                        div()
                            .text_size(px(88.))
                            .font_weight(FontWeight::BOLD)
                            .child(reading.map_or("–".into(), |r| tuner::name(r.1))),
                    ),
            )
            .child(div().text_color(color).child(match reading {
                Some(_) if cents.abs() < 3. => "in tune".to_string(),
                Some(_) => format!("{cents:+.0} cents"),
                None => " ".into(),
            }))
            .child(needle)
            .child(div().text_sm().text_color(muted).child(detail))
            .child(h_flex().flex_wrap().justify_center().gap_1().children(
                tuner::TUNINGS.iter().enumerate().map(|(i, t)| {
                    Button::new(("tuning", i))
                        .xsmall()
                        .label(t.name)
                        .when(i == self.tuning, |b| b.primary())
                        .when(i != self.tuning, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.tuning = i;
                            cx.notify();
                        }))
                }),
            ))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("a4-down")
                            .xsmall()
                            .label("−")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.a4 = (this.a4 - 1.).max(430.);
                                cx.notify();
                            })),
                    )
                    .child(div().text_sm().child(format!("A4 = {:.0} Hz", self.a4)))
                    .child(
                        Button::new("a4-up")
                            .xsmall()
                            .label("+")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.a4 = (this.a4 + 1.).min(450.);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("Monitor muted while tuning · Esc closes"),
            )
    }

    /// Visuals to draw, when they are on and there is audio.
    fn active_viz(&self) -> Option<&viz::Viz> {
        (self.visuals && self.monitor.is_some()).then_some(&self.viz)
    }

    fn nudge_gain(&mut self, db: f32, cx: &mut Context<Self>) {
        self.monitor_gain = (self.monitor_gain + db).clamp(-12., 30.);
        if let Some(m) = &self.monitor {
            m.shared.set_gain_db(self.monitor_gain);
        }
        cx.notify();
    }

    fn set_pedal_style(&mut self, style: pedal::Style, cx: &mut Context<Self>) {
        self.pedal_style = style;
        if let Err(e) = style.save() {
            self.status = format!("Could not save the pedal style: {e}").into();
        }
        cx.notify();
    }

    fn set_buffer(&mut self, frames: u32, cx: &mut Context<Self>) {
        self.monitor_buffer = frames;
        if self.monitor.is_some() {
            self.toggle_monitor(cx);
            self.toggle_monitor(cx);
        }
        cx.notify();
    }

    /// Unified title bar: app and pedal on the left, monitor and global actions on the right.
    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let device = match &self.device {
            Some(d) => format!("{} · {}", d.name, d.firmware),
            None => "offline".to_string(),
        };
        TitleBar::new().h(px(TOOLBAR_HEIGHT)).child(
            h_flex()
                .w_full()
                .pr_3()
                .gap_3()
                .child(
                    div()
                        .size_7()
                        .rounded_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(lcd_bg(&theme))
                        .child(icon("icons/guitar.svg").small().text_color(amber(&theme))),
                )
                .child(
                    v_flex()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("dnafx studio"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(device),
                        ),
                )
                .child(div().flex_1())
                .child(
                    Switch::new("monitor")
                        .checked(self.monitor.is_some())
                        .label("Monitor")
                        .tooltip("Hear the pedal's USB audio (OTG port) on this Mac")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_monitor(cx))),
                )
                .when(self.monitor.is_some(), |d| {
                    d.child(
                        v_flex()
                            .gap_1()
                            .child(meter_bar(None, self.meter[0], 64.))
                            .child(meter_bar(None, self.meter[1], 64.)),
                    )
                })
                .child(
                    Button::new("tuner")
                        .small()
                        .ghost()
                        .selected(self.tuner.is_some())
                        .icon(icon("icons/gauge.svg"))
                        .tooltip("Tuner (⌘T), uses the pedal's USB audio")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_tuner(cx))),
                )
                .child(
                    Button::new("visuals")
                        .small()
                        .ghost()
                        .selected(self.visuals)
                        .icon(icon("icons/sparkles.svg"))
                        .tooltip("Visuals: make the window react to the sound while monitoring")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.visuals = !this.visuals;
                            this.viz = viz::Viz::default();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("connect")
                        .small()
                        .ghost()
                        .icon(icon(if self.device.is_some() {
                            "icons/refresh-cw.svg"
                        } else {
                            "icons/usb.svg"
                        }))
                        .tooltip(if self.device.is_some() {
                            "Reload presets from the pedal"
                        } else {
                            "Connect to the pedal"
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
                        .tooltip("Open a backup to edit offline")
                        .on_click(cx.listener(|this, _, _, cx| this.open_backup(cx))),
                )
                .child(
                    Button::new("advanced")
                        .small()
                        .ghost()
                        .selected(self.advanced)
                        .icon(icon("icons/sliders-horizontal.svg"))
                        .tooltip("Advanced: latency, buffer size, gain")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.advanced = !this.advanced;
                            cx.notify();
                        })),
                ),
        )
    }

    fn render_advanced(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let heading = |text: &'static str| {
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.muted_foreground)
                .child(text)
        };
        let row = |label: &str, value: String| {
            h_flex()
                .justify_between()
                .text_sm()
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(label.to_string()),
                )
                .child(div().font_family("Menlo").child(value))
        };
        let mut audio = v_flex().gap_2().child(heading("MONITOR LATENCY"));
        match &self.monitor {
            Some(m) => {
                let [input, queue, output] = m.latency_ms();
                let total = input + queue + output;
                let part = |ms: f32, color: u32| {
                    div()
                        .h_full()
                        .bg(rgb(color))
                        .w(relative((ms / total.max(0.1)).clamp(0., 1.)))
                };
                audio = audio
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap_1()
                            .child(
                                div()
                                    .font_family("Menlo")
                                    .text_size(px(32.))
                                    .text_color(amber(&theme))
                                    .child(format!("{total:.1}")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child("ms through the Mac"),
                            ),
                    )
                    .child(
                        h_flex()
                            .h(px(8.))
                            .w_full()
                            .rounded_full()
                            .overflow_hidden()
                            .bg(theme.muted)
                            .child(part(input, 0x60a5fa))
                            .child(part(queue, 0xfbbf24))
                            .child(part(output, 0x4ade80)),
                    )
                    .child(row(
                        "Input device",
                        format!("{input:.1} ms · {}", m.input_buffer),
                    ))
                    .child(row("Queue", format!("{queue:.1} ms")))
                    .child(row(
                        "Output device",
                        format!("{output:.1} ms · {}", m.output_buffer),
                    ))
                    .child(row("Dropouts", m.shared.dropouts().to_string()))
                    .child(row("Rates", format!("{} → {} Hz", m.rate, m.output_rate)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "→ {}. Device times are what macOS reports, buffer included; the pedal's own processing comes on top{}.",
                                m.output_name,
                                if m.bluetooth {
                                    "; Bluetooth adds 100+ ms"
                                } else {
                                    ""
                                }
                            )),
                    );
            }
            None => {
                audio = audio.child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("Turn on Monitor in the toolbar to measure it."),
                )
            }
        }
        let buffers = h_flex().gap_1().children(monitor::BUFFER_SIZES.map(|n| {
            Button::new(("buffer", n as usize))
                .xsmall()
                .flex_1()
                .label(n.to_string())
                .when(n == self.monitor_buffer, |b| b.primary())
                .on_click(cx.listener(move |this, _, _, cx| this.set_buffer(n, cx)))
        }));
        v_flex()
            .id("advanced")
            .w(px(ADVANCED_WIDTH))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .p_4()
            .gap_5()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                v_flex()
                    .gap_2()
                    .child(heading("APPEARANCE"))
                    .child(h_flex().gap_1().children(prefs::Appearance::ALL.map(|a| {
                        Button::new(a.name())
                            .xsmall()
                            .flex_1()
                            .label(a.name())
                            .when(a == self.appearance, |b| b.primary())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_appearance(a, window, cx)
                            }))
                    }))),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(heading("PEDAL STYLE"))
                    .child(h_flex().gap_1().children(pedal::Style::ALL.map(|style| {
                        Button::new(style.name())
                            .xsmall()
                            .flex_1()
                            .label(style.name())
                            .when(style == self.pedal_style, |b| b.primary())
                            .on_click(cx.listener(move |this, _, _, cx| this.set_pedal_style(style, cx)))
                    }))),
            )
            .child(audio)
            .child(
                v_flex()
                    .gap_2()
                    .child(heading("BUFFER SIZE (FRAMES)"))
                    .child(buffers)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Smaller is snappier. Go up if Dropouts keeps counting or you hear crackles."),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(heading("GAIN AND LEVEL"))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("gain-down").small().label("−").on_click(cx.listener(|this, _, _, cx| this.nudge_gain(-3., cx))))
                            .child(div().flex_1().text_center().font_family("Menlo").child(format!("{:+.0} dB", self.monitor_gain)))
                            .child(Button::new("gain-up").small().label("+").on_click(cx.listener(|this, _, _, cx| this.nudge_gain(3., cx)))),
                    )
                    .child(meter_bar(Some("L"), self.meter[0], 220.))
                    .child(meter_bar(Some("R"), self.meter[1], 220.)),
            )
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
                self.irs = None;
                if self.tab == Tab::Irs {
                    self.refresh_irs(cx);
                }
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
                    let mac_amp = self.rig.is_on();
                    let ours = &self.presets[i].blocks;
                    self.presets[i].blocks = current
                        .blocks
                        .into_iter()
                        .enumerate()
                        .map(|(b, block)| from_pedal(b, block, &ours[b], mac_amp))
                        .collect();
                    self.presets[i].exp = current.exp;
                }
                if self.rig.is_on() {
                    self.bypass_pedal_amp(cx);
                }
            }
            SessionEvent::Pedal(Event::PresetSelected(slot)) => {
                if let Some(i) = self.index_of(slot) {
                    self.revert(self.selected);
                    self.selected = i;
                }
                if self.rig.is_on() {
                    self.bypass_pedal_amp(cx);
                }
            }
            SessionEvent::Pedal(Event::BlockChanged { index, block }) => {
                let mac_amp = self.rig.is_on();
                if let Some(p) = self.presets.get_mut(self.selected) {
                    p.blocks[index] = from_pedal(index, block, &p.blocks[index], mac_amp);
                    self.block = index;
                }
            }
            SessionEvent::Pedal(Event::WriteOk) => {
                if let Some(p) = self.pending_write.take()
                    && let Some(i) = self.index_of(p.slot)
                {
                    self.status = format!("Saved {}", slot_label(&p)).into();
                    self.stored[i] = p.clone();
                    self.presets[i] = p;
                    if i != self.selected {
                        self.select_preset(i, cx);
                    }
                }
            }
            SessionEvent::Pedal(Event::Screen(s)) => {
                if s == screen::TUNER {
                    self.open_tuner(true, cx);
                } else if self.tuner.as_ref().is_some_and(|t| t.from_pedal) {
                    self.close_tuner(cx);
                }
                return;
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
    fn edit_block(
        &mut self,
        key: Option<history::Key>,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Block),
    ) {
        self.edit_block_at(self.block, key, cx, f);
    }

    fn edit_block_at(
        &mut self,
        index: usize,
        key: Option<history::Key>,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Block),
    ) {
        let Some(before) = self.presets.get(self.selected).cloned() else {
            return;
        };
        let mut block = before.blocks[index].clone();
        f(&mut block);
        if block != before.blocks[index] {
            self.history().record(key, &before);
            self.send_block(index, &block);
            self.presets[self.selected].blocks[index] = block;
            cx.notify();
        }
    }

    fn history_for_selected(&self) -> Option<&History<Preset>> {
        let slot = self.presets.get(self.selected)?.slot;
        (self.history.0 == slot).then_some(&self.history.1)
    }

    fn history(&mut self) -> &mut History<Preset> {
        let slot = self.presets.get(self.selected).map_or(0, |p| p.slot);
        if self.history.0 != slot {
            self.history = (slot, History::default());
        }
        &mut self.history.1
    }

    /// Shows `preset` (keeping the typed name) and sends the blocks that differ to the pedal.
    fn apply(&mut self, mut preset: Preset, cx: &mut Context<Self>) {
        let current = &self.presets[self.selected];
        preset.name = current.name.clone();
        for (i, (new, old)) in preset.blocks.iter().zip(&current.blocks).enumerate() {
            if new != old {
                self.send_block(i, new);
            }
        }
        self.presets[self.selected] = preset;
        self.editor_key = None;
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.presets.get(self.selected).cloned() else {
            return;
        };
        if let Some(p) = self.history().undo(&current) {
            self.apply(p, cx);
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.presets.get(self.selected).cloned() else {
            return;
        };
        if let Some(p) = self.history().redo(&current) {
            self.apply(p, cx);
        }
    }

    /// Back to what the pedal has stored, as one undoable step.
    fn revert_to_stored(&mut self, cx: &mut Context<Self>) {
        let (Some(current), Some(stored)) = (
            self.presets.get(self.selected).cloned(),
            self.stored.get(self.selected).cloned(),
        ) else {
            return;
        };
        if current.blocks != stored.blocks || current.exp != stored.exp {
            self.history().record(None, &current);
            self.apply(stored, cx);
        }
    }

    fn step_preset(&mut self, delta: isize, cx: &mut Context<Self>) {
        let last = self.presets.len().saturating_sub(1);
        let i = self.selected.saturating_add_signed(delta).min(last);
        if !self.presets.is_empty() && i != self.selected {
            self.select_preset(i, cx);
        }
    }

    fn step_setlist(&mut self, delta: isize, cx: &mut Context<Self>) {
        let current = self.presets.get(self.selected).map_or(0, |p| p.slot);
        if let Some(i) = self
            .setlist
            .step(current, delta)
            .and_then(|slot| self.index_of(slot))
        {
            self.select_preset(i, cx);
        }
    }

    fn toggle_setlist(&mut self, slot: u8, cx: &mut Context<Self>) {
        match self.setlist.slots.iter().position(|&s| s == slot) {
            Some(i) => {
                self.setlist.slots.remove(i);
            }
            None => self.setlist.slots.push(slot),
        }
        if let Err(e) = self.setlist.save() {
            self.status = format!("Could not save the setlist: {e}").into();
        }
        cx.notify();
    }

    fn param_def(&self, slot: usize) -> Option<&'static ParamDef> {
        let block = &self.presets.get(self.selected)?.blocks[self.block];
        block
            .def(self.block)
            .1?
            .params
            .iter()
            .find(|d| d.slot == slot)
    }

    fn set_param(&mut self, slot: usize, value: i32, cx: &mut Context<Self>) {
        let Some(def) = self.param_def(slot) else {
            return;
        };
        let raw = def.to_raw(value);
        let key = (self.block, slot);
        self.edit_block(Some(key), cx, |b| b.params[slot] = raw);
    }

    fn param_value(&self, slot: usize) -> Option<i32> {
        let raw = self.presets.get(self.selected)?.blocks[self.block].params[slot];
        Some(self.param_def(slot)?.to_display(raw))
    }

    fn save_target_slot(&self, cx: &App) -> Option<u8> {
        let label = self.save_target.read(cx).selected_value()?;
        label.get(1..4)?.parse().ok()
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(mut p) = self.presets.get(self.selected).cloned() else {
            return;
        };
        let Some(target) = self.save_target_slot(cx) else {
            return;
        };
        p.slot = target;
        match protocol::write_preset(&p) {
            Ok(msg) if self.session.is_some() => {
                self.status = format!("Saving {}…", slot_label(&p)).into();
                self.pending_write = Some(p);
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

    /// Loads a .phb file into the selected preset (unsaved) and plays it on the pedal.
    fn import_phb(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import preset".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let json = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    serde_json::from_str::<serde_json::Value>(&s).map_err(|e| e.to_string())
                });
            let _ = this.update(cx, |this, cx| {
                let Some(base) = this.presets.get(this.selected).cloned() else {
                    return;
                };
                match json.and_then(|j| Preset::from_phb(&j, &base).map_err(|e| e.to_string())) {
                    Ok(p) => this.load_into_selected(p, &path.display().to_string(), cx),
                    Err(e) => this.status = format!("Import failed: {e}").into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts `preset` into the selected slot as an unsaved, undoable edit and plays it on the pedal.
    fn load_into_selected(&mut self, mut preset: Preset, label: &str, cx: &mut Context<Self>) {
        let Some(current) = self.presets.get(self.selected).cloned() else {
            return;
        };
        preset.slot = current.slot;
        self.history().record(None, &current);
        for (i, (new, old)) in preset.blocks.iter().zip(&current.blocks).enumerate() {
            if new != old {
                self.send_block(i, new);
            }
        }
        self.presets[self.selected] = preset;
        // None also refreshes the name field.
        self.editor_key = None;
        self.status = format!("Loaded {label} into P{:03} (not saved yet)", current.slot).into();
        cx.notify();
    }

    fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        if tab == Tab::Library && self.library.is_none() {
            self.library = Some(library::scan(&self.library_dir));
        }
        if tab == Tab::Irs && self.irs.is_none() {
            self.refresh_irs(cx);
        }
        cx.notify();
    }

    // ---- custom IRs ----

    /// Runs `job` on the pedal connection and hands its result to `done` on the UI thread.
    fn pedal_job<T: Send + 'static>(
        &mut self,
        label: &str,
        job: impl FnOnce(&mut dnafx::usb::Pedal) -> dnafx::usb::Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (tx, rx) = futures::channel::oneshot::channel();
        let started = self.session.as_ref().is_some_and(|s| {
            s.run(move |pedal| {
                let _ = tx.send(job(pedal));
            })
        });
        if !started {
            self.status = "Connect the pedal to manage IRs".into();
            cx.notify();
            return;
        }
        self.ir_busy = true;
        self.status = label.to_string().into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            let _ = this.update(cx, |this, cx| {
                this.ir_busy = false;
                match result {
                    Ok(Ok(value)) => done(this, value, cx),
                    Ok(Err(e)) => this.status = format!("Pedal error: {e}").into(),
                    Err(_) => this.status = "Pedal connection lost".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_irs(&mut self, cx: &mut Context<Self>) {
        self.pedal_job(
            "Reading custom IRs…",
            |pedal| pedal.read_ir_bank(),
            |this, bank, _| {
                this.irs = Some(bank);
                this.status = "Custom IRs loaded".into();
            },
            cx,
        );
    }

    fn ir_used(&self, slot: u8) -> Option<String> {
        let (name, samples) = self.irs.as_ref()?.get(slot as usize - 1)?;
        (!dnafx::ir::is_unused(name, samples)).then(|| name.clone())
    }

    /// Asks before replacing or clearing a used slot, then runs `go`.
    fn confirm_ir(
        &mut self,
        slot: u8,
        verb: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        go: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let Some(name) = self.ir_used(slot) else {
            return go(self, cx);
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("{verb} \"{name}\" in CAB {slot}?"),
            Some("Presets that use this slot will sound different."),
            &[verb, "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |this, cx| go(this, cx));
            }
        })
        .detach();
    }

    fn import_ir(
        &mut self,
        slot: u8,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let samples = match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| dnafx::ir::from_wav(&b).map_err(|e| e.to_string()))
        {
            Ok(s) => s,
            Err(e) => {
                self.status = format!("Can't use {}: {e}", path.display()).into();
                cx.notify();
                return;
            }
        };
        let name = path
            .file_stem()
            .map_or("IR".into(), |s| s.to_string_lossy().into_owned());
        self.confirm_ir(slot, "Replace", window, cx, move |this, cx| {
            this.pedal_job(
                &format!("Uploading {name} to CAB {slot}…"),
                move |pedal| {
                    pedal.upload_ir(slot, &name, &samples)?;
                    pedal.read_ir_bank()
                },
                move |this, bank, _| {
                    this.irs = Some(bank);
                    this.status = format!("CAB {slot} updated").into();
                },
                cx,
            )
        });
    }

    fn pick_ir(&mut self, slot: u8, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(format!("Import into CAB {slot}").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            cx.update(|cx| {
                let Some(window) = cx.active_window() else {
                    return;
                };
                let _ = window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.import_ir(slot, path, window, cx));
                });
            });
        })
        .detach();
    }

    fn delete_ir(&mut self, slot: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_ir(slot, "Delete", window, cx, move |this, cx| {
            this.pedal_job(
                &format!("Clearing CAB {slot}…"),
                move |pedal| {
                    pedal.delete_ir(slot)?;
                    pedal.read_ir_bank()
                },
                move |this, bank, _| {
                    this.irs = Some(bank);
                    this.status = format!("CAB {slot} cleared").into();
                },
                cx,
            )
        });
    }

    fn export_ir(&mut self, slot: u8, cx: &mut Context<Self>) {
        let Some((name, samples)) = self
            .irs
            .as_ref()
            .and_then(|b| b.get(slot as usize - 1))
            .cloned()
        else {
            return;
        };
        let path =
            cx.prompt_for_new_path(&self.library_dir, Some(&dnafx::ir::file_name(slot, &name)));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let result = std::fs::write(&path, dnafx::ir::to_wav(&samples));
            let _ = this.update(cx, |this, cx| {
                this.status = match result {
                    Ok(()) => format!("Saved {}", path.display()),
                    Err(e) => format!("Export failed: {e}"),
                }
                .into();
                cx.notify();
            });
        })
        .detach();
    }

    fn get_irs(&mut self, url: &'static str, cx: &mut Context<Self>) {
        cx.open_url(url);
        self.status = "Download the pack, then drop it (or its folder) on Try".into();
        cx.notify();
    }

    // ---- Mac amp (NAM) ----

    /// Turns the Mac amp on or off. On starts the monitor and turns the pedal's AMP and CAB
    /// off live; off sends them back as the app shows them.
    fn set_mac_amp(&mut self, on: bool, cx: &mut Context<Self>) {
        if on && self.monitor.is_none() {
            self.toggle_monitor(cx);
            if self.monitor.is_none() {
                return;
            }
        }
        self.rig.on.store(on, std::sync::atomic::Ordering::Relaxed);
        if on {
            self.bypass_pedal_amp(cx);
            self.status = match (&self.nam, &self.monitor) {
                (None, _) => "Mac amp on: pick a model below".into(),
                (Some(n), Some(m)) if n.rate as u32 != m.output_rate => format!(
                    "{} expects {:.0} kHz but the output runs at {:.1} kHz: it will sound a bit off. Set the output to {:.0} kHz in Audio MIDI Setup",
                    n.name,
                    n.rate / 1000.,
                    m.output_rate as f32 / 1000.,
                    n.rate / 1000.
                )
                .into(),
                (Some(n), _) => format!("Mac amp: {}", n.name).into(),
            };
        } else {
            self.bypass_pedal_amp(cx);
            self.status = "Mac amp off, the pedal's AMP and CAB are back".into();
        }
        cx.notify();
    }

    /// Sends the AMP and CAB blocks again, off while the Mac amp is on, also after preset changes.
    fn bypass_pedal_amp(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.presets.get(self.selected).cloned() else {
            return;
        };
        for i in [macamp::PEDAL_AMP_BLOCK, CAB_BLOCK] {
            self.send_block(i, &p.blocks[i]);
        }
        cx.notify();
    }

    /// Sends a block live. The Mac amp's bypass is applied only here, never to the preset,
    /// so saving, undo and the diff against the stored preset don't see it.
    fn send_block(&self, index: usize, block: &Block) {
        self.send(protocol::set_block(
            index,
            &live_block(index, block, self.rig.is_on()),
        ));
    }

    fn add_nam_paths(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    paths
                        .iter()
                        .map(|p| irsource::files_in(p, &ir_cache(), "nam"))
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let before = this.nam_models.len();
                for f in found {
                    match f {
                        Ok(models) => this.nam_models.extend(models),
                        Err(e) => this.status = e.into(),
                    }
                }
                this.nam_models.sort();
                this.nam_models.dedup();
                this.status = match this.nam_models.len() - before {
                    0 => "No .nam models found there".into(),
                    n => format!("{n} models added").into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_nam(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Add models".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.add_nam_paths(paths, cx));
        })
        .detach();
    }

    /// Loads a model off the UI thread and swaps it into the running amp.
    fn load_nam(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.status = "Loading model…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let loaded = cx
                .background_spawn(async move { macamp::load_model(&p) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match loaded {
                    Ok(l) => {
                        let old = {
                            let mut amp = this.rig.amp.lock().unwrap_or_else(|e| e.into_inner());
                            amp.trim = l.trim;
                            amp.model.replace(l.model)
                        };
                        drop(old);
                        this.status = format!("Mac amp: {}", l.name).into();
                        this.nam = Some(NamInfo {
                            path,
                            name: l.name,
                            detail: l.detail,
                            rate: l.rate,
                            includes_cab: l.includes_cab,
                        });
                        this.apply_cab(cx);
                        this.set_mac_amp(true, cx);
                    }
                    Err(e) => this.status = format!("Can't load model: {e}").into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts the chosen cab IR into the amp, or none when the model already has a cab.
    fn apply_cab(&mut self, cx: &mut Context<Self>) {
        let rate = self.monitor.as_ref().map_or(48_000, |m| m.output_rate);
        let skip = self.nam.as_ref().is_some_and(|n| n.includes_cab);
        let cab = match (&self.nam_cab, skip) {
            (Some(path), false) => match macamp::load_cab(path, rate) {
                Ok(fir) => Some(fir),
                Err(e) => {
                    self.status = format!("Can't use cab: {e}").into();
                    None
                }
            },
            _ => None,
        };
        let old = {
            let mut amp = self.rig.amp.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut amp.cab, cab)
        };
        drop(old);
        cx.notify();
    }

    fn set_nam_cab(&mut self, path: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        self.nam_cab = path;
        self.apply_cab(cx);
    }

    fn pick_nam_cab(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use as cab".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.set_nam_cab(paths.first().cloned(), cx));
        })
        .detach();
    }

    fn nudge_nam_gain(&mut self, which: usize, db: f32, cx: &mut Context<Self>) {
        self.nam_gains[which] = (self.nam_gains[which] + db).clamp(-24., 24.);
        self.rig.set_gains_db(self.nam_gains[0], self.nam_gains[1]);
        cx.notify();
    }

    fn render_amp_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let heading = |text: String| {
            div()
                .px_3()
                .pt_4()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(muted)
                .child(text)
                .into_any_element()
        };
        let mut rows = vec![
            div()
                .px_3()
                .pb_2()
                .child(
                    Switch::new("mac-amp")
                        .checked(self.rig.is_on())
                        .label("Use Mac amp")
                        .tooltip(
                            "Play a NAM model on this Mac; turns the pedal's AMP and CAB off live",
                        )
                        .on_click(cx.listener(|this, on: &bool, _, cx| this.set_mac_amp(*on, cx))),
                )
                .into_any_element(),
        ];
        rows.push(
            v_flex()
                .mx_2()
                .p_3()
                .gap_1()
                .rounded_md()
                .bg(rgb(LCD_BG))
                .text_color(rgb(LCD_TEXT))
                .child(
                    div().text_sm().truncate().child(
                        self.nam
                            .as_ref()
                            .map_or("No model".to_string(), |n| n.name.clone()),
                    ),
                )
                .child(
                    div()
                        .text_xs()
                        .truncate()
                        .text_color(muted)
                        .child(match &self.nam {
                            Some(n) => format!(
                                "{}{}{:.0} kHz{}",
                                n.detail,
                                if n.detail.is_empty() { "" } else { " · " },
                                n.rate / 1000.,
                                if n.includes_cab {
                                    " · cab included"
                                } else {
                                    ""
                                }
                            ),
                            None => "Add .nam files below and click one".into(),
                        }),
                )
                .into_any_element(),
        );
        let gain_row = |label: &'static str, which: usize, cx: &mut Context<Self>| {
            h_flex()
                .px_3()
                .py_1()
                .gap_2()
                .items_center()
                .child(div().w_16().text_xs().text_color(muted).child(label))
                .child(
                    Button::new(("nam-gain-down", which))
                        .xsmall()
                        .label("−")
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.nudge_nam_gain(which, -3., cx)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .text_center()
                        .text_sm()
                        .child(format!("{:+.0} dB", self.nam_gains[which])),
                )
                .child(
                    Button::new(("nam-gain-up", which))
                        .xsmall()
                        .label("+")
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.nudge_nam_gain(which, 3., cx)),
                        ),
                )
                .into_any_element()
        };
        rows.push(heading("LEVELS".into()));
        rows.push(gain_row("Input", 0, cx));
        rows.push(gain_row("Output", 1, cx));

        rows.push(heading("CAB".into()));
        let cab_skipped = self.nam.as_ref().is_some_and(|n| n.includes_cab);
        rows.push(
            h_flex()
                .id("nam-cab")
                .mx_2()
                .px_1()
                .py_1()
                .gap_1()
                .rounded_md()
                .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().accent))
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    this.set_nam_cab(paths.paths().first().cloned(), cx)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px_1()
                        .text_xs()
                        .truncate()
                        .when(self.nam_cab.is_none() || cab_skipped, |d| {
                            d.text_color(muted)
                        })
                        .child(match (&self.nam_cab, cab_skipped) {
                            (_, true) => "Model includes a cab".to_string(),
                            (Some(p), false) => irsource::label(p),
                            (None, false) => "No cab: drop an IR WAV here".into(),
                        }),
                )
                .child(
                    Button::new("nam-cab-pick")
                        .xsmall()
                        .ghost()
                        .icon(icon("icons/folder-open.svg"))
                        .tooltip("Pick a cab IR WAV")
                        .on_click(cx.listener(|this, _, _, cx| this.pick_nam_cab(cx))),
                )
                .when(self.nam_cab.is_some(), |d| {
                    d.child(
                        Button::new("nam-cab-clear")
                            .xsmall()
                            .ghost()
                            .icon(icon("icons/x.svg"))
                            .tooltip("No cab")
                            .on_click(cx.listener(|this, _, _, cx| this.set_nam_cab(None, cx))),
                    )
                })
                .into_any_element(),
        );
        if self.nam_cab.is_none() {
            let tries: Vec<_> = self.ir_tries.iter().take(1).cloned().collect();
            for path in tries {
                rows.push(
                    div()
                        .px_3()
                        .text_xs()
                        .text_color(muted)
                        .child(format!(
                            "Tip: IR WAVs from the IRs tab work here, e.g. {}",
                            irsource::label(&path)
                        ))
                        .into_any_element(),
                );
            }
        }

        let mut models: Vec<AnyElement> = vec![
            h_flex()
                .pr_2()
                .child(
                    div()
                        .flex_1()
                        .child(heading(format!("MODELS ({})", self.nam_models.len()))),
                )
                .child(
                    Button::new("nam-add")
                        .xsmall()
                        .ghost()
                        .icon(icon("icons/folder-open.svg"))
                        .tooltip("Add .nam files, folders or archives")
                        .on_click(cx.listener(|this, _, _, cx| this.pick_nam(cx))),
                )
                .into_any_element(),
        ];
        if self.nam_models.is_empty() {
            models.push(
                div()
                    .px_3()
                    .text_xs()
                    .text_color(muted)
                    .child("Drop .nam files, a folder or a zip here.")
                    .into_any_element(),
            );
        }
        for (n, path) in self
            .nam_models
            .iter()
            .filter(|p| {
                self.filter.is_empty() || irsource::label(p).to_lowercase().contains(&self.filter)
            })
            .take(200)
            .enumerate()
        {
            let active = self.nam.as_ref().is_some_and(|m| &m.path == path);
            let p = path.clone();
            models.push(
                div()
                    .id(("nam-model", n))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .truncate()
                    .when(active, |d| {
                        d.bg(theme.accent).text_color(theme.accent_foreground)
                    })
                    .when(!active, |d| d.hover(|d| d.bg(theme.secondary_hover)))
                    .child(irsource::label(path))
                    .on_click(cx.listener(move |this, _, _, cx| this.load_nam(p.clone(), cx)))
                    .into_any_element(),
            );
        }
        rows.push(
            v_flex()
                .id("nam-models")
                .pb_2()
                .rounded_md()
                .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().accent))
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    this.add_nam_paths(paths.paths().to_vec(), cx)
                }))
                .children(models)
                .into_any_element(),
        );
        rows.push(heading("GET MODELS".into()));
        rows.push(
            h_flex()
                .id("nam-tone3000")
                .gap_2()
                .px_3()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .hover(|d| d.bg(theme.secondary_hover))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().child("TONE3000 amp models"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child("Free NAM captures of real amps"),
                        ),
                )
                .child(icon("icons/external-link.svg").xsmall())
                .on_click(|_, _, cx| cx.open_url(macamp::TONE3000_AMPS))
                .into_any_element(),
        );
        rows
    }

    /// Picks IR packs on disk (WAV, archive or folder) to try.
    fn add_ir_pack(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Add IRs".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.add_ir_paths(paths, cx));
        })
        .detach();
    }

    /// Adds the WAVs in `paths` (files, archives or folders) to the Try list.
    fn add_ir_paths(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        self.status = "Looking for IRs…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    paths
                        .iter()
                        .map(|p| irsource::wavs_in(p, &ir_cache()))
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let mut added = 0;
                this.status = "".into();
                for wavs in found {
                    match wavs {
                        Ok(w) => {
                            added += w.len();
                            this.ir_tries.splice(0..0, w).for_each(drop);
                        }
                        Err(e) => this.status = e.into(),
                    }
                }
                if this.status.is_empty() {
                    this.status = match added {
                        0 => "No WAV files found there".into(),
                        n => format!("{n} IRs ready to try").into(),
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Uploads `path` to the scratch slot and switches the selected preset's cab to it, unsaved.
    fn try_ir(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let samples = match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| dnafx::ir::from_wav(&b).map_err(|e| e.to_string()))
        {
            Ok(s) => s,
            Err(e) => {
                self.status = format!("Can't use {}: {e}", path.display()).into();
                cx.notify();
                return;
            }
        };
        let name = path
            .file_stem()
            .map_or("IR".into(), |s| s.to_string_lossy().into_owned());
        self.pedal_job(
            &format!("Trying {name}…"),
            move |pedal| {
                pedal.upload_ir(SCRATCH_SLOT, &name, &samples)?;
                pedal.read_ir_bank()
            },
            move |this, bank, cx| {
                this.irs = Some(bank);
                this.edit_block_at(CAB_BLOCK, None, cx, |b| {
                    b.on = true;
                    b.effect = CAB_USER_BASE + SCRATCH_SLOT as u16;
                });
                this.status = format!(
                    "Playing {} from CAB {SCRATCH_SLOT} (preset not saved)",
                    irsource::label(&path)
                )
                .into();
                this.ir_trying = Some(path);
            },
            cx,
        );
    }

    /// Imports `path` into the first empty slot other than the scratch slot.
    fn keep_ir(&mut self, path: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        match (1..SCRATCH_SLOT).find(|&s| self.ir_used(s).is_none()) {
            Some(slot) => self.import_ir(slot, path, window, cx),
            None => {
                self.status = "No empty slot: drop the file on a slot above to replace one".into();
                cx.notify();
            }
        }
    }

    fn render_ir_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let heading = |text: String| {
            div()
                .px_3()
                .pt_4()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.muted_foreground)
                .child(text)
                .into_any_element()
        };
        let mut rows = self.render_ir_slots(cx);

        let mut tries: Vec<AnyElement> = Vec::new();
        tries.push(
            h_flex()
                .pr_2()
                .child(div().flex_1().child(heading(if self.ir_tries.is_empty() {
                    "TRY".into()
                } else {
                    format!("TRY ({})", self.ir_tries.len())
                })))
                .child(
                    Button::new("ir-add-pack")
                        .xsmall()
                        .ghost()
                        .icon(icon("icons/folder-open.svg"))
                        .tooltip("Add IRs from a file, archive or folder on this Mac")
                        .on_click(cx.listener(|this, _, _, cx| this.add_ir_pack(cx))),
                )
                .into_any_element(),
        );
        if self.ir_tries.is_empty() {
            tries.push(
                div()
                    .px_3()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Drop WAVs, a pack folder or a zip here, or pick them with the folder button.")
                    .into_any_element(),
            );
        }
        const SHOWN: usize = 150;
        let matches: Vec<_> = self
            .ir_tries
            .iter()
            .filter(|p| {
                self.filter.is_empty() || irsource::label(p).to_lowercase().contains(&self.filter)
            })
            .collect();
        let busy = self.ir_busy || self.session.is_none();
        for (n, path) in matches.iter().take(SHOWN).enumerate() {
            let playing = self.ir_trying.as_ref() == Some(*path);
            let (try_path, keep_path) = ((*path).clone(), (*path).clone());
            tries.push(
                h_flex()
                    .id(("ir-try-row", n))
                    .gap_1()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .when(playing, |d| {
                        d.bg(theme.accent).text_color(theme.accent_foreground)
                    })
                    .when(!playing, |d| d.hover(|d| d.bg(theme.secondary_hover)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .truncate()
                            .child(irsource::label(path)),
                    )
                    .child(
                        Button::new(("ir-try", n))
                            .xsmall()
                            .ghost()
                            .disabled(busy)
                            .icon(icon("icons/play.svg"))
                            .tooltip("Try: load into CAB 10 and use it in this preset (not saved)")
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.try_ir(try_path.clone(), cx)
                                }),
                            ),
                    )
                    .child(
                        Button::new(("ir-keep", n))
                            .xsmall()
                            .ghost()
                            .disabled(busy)
                            .icon(icon("icons/save.svg"))
                            .tooltip("Keep: copy into the first empty slot")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.keep_ir(keep_path.clone(), window, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        if matches.len() > SHOWN {
            tries.push(
                div()
                    .px_3()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "{} more, type to filter (e.g. SM57)",
                        matches.len() - SHOWN
                    ))
                    .into_any_element(),
            );
        }

        rows.push(
            v_flex()
                .id("ir-try")
                .pb_2()
                .rounded_md()
                .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().accent))
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    this.add_ir_paths(paths.paths().to_vec(), cx)
                }))
                .children(tries)
                .into_any_element(),
        );
        rows.push(heading("GET FREE IRS".into()));
        let link_row = |id: (&'static str, usize),
                        title: String,
                        detail: String,
                        url: &'static str,
                        cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .gap_2()
                .px_3()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .hover(|d| d.bg(theme.secondary_hover))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().truncate().child(title))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(detail),
                        ),
                )
                .child(icon("icons/external-link.svg").xsmall())
                .on_click(cx.listener(move |this, _, _, cx| this.get_irs(url, cx)))
                .into_any_element()
        };
        for (n, pack) in irsource::RECOMMENDED.iter().enumerate() {
            rows.push(link_row(
                ("ir-pack", n),
                pack.name.into(),
                format!("{}. {}", pack.cabs, pack.note),
                pack.url,
                cx,
            ));
        }
        rows.push(link_row(
            ("ir-pack", 100),
            "TONE3000 cab IRs".into(),
            "Community library, thousands of free cab IRs".into(),
            irsource::TONE3000_CABS,
            cx,
        ));
        rows.push(link_row(
            ("ir-pack", 101),
            "Browse TONE3000".into(),
            "All IRs: cabs, rooms, acoustic bodies".into(),
            irsource::TONE3000_IRS,
            cx,
        ));
        rows
    }

    fn render_ir_slots(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        if self.session.is_none() {
            return vec![
                div()
                    .p_3()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("Connect the pedal to manage its custom cabinet IRs.")
                    .into_any_element(),
            ];
        }
        if self.irs.is_none() {
            return vec![
                div()
                    .p_3()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(if self.ir_busy {
                        "Reading…"
                    } else {
                        "Couldn't read the IRs. Click the IRs tab to try again."
                    })
                    .into_any_element(),
            ];
        }
        dnafx::ir::CAB_SLOTS
            .map(|slot| {
                let used = self.ir_used(slot);
                let busy = self.ir_busy;
                h_flex()
                    .id(("ir", slot as usize))
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .hover(|d| d.bg(theme.secondary_hover))
                    .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().accent))
                    .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                        if let Some(path) = paths.paths().first().cloned() {
                            this.import_ir(slot, path, window, cx);
                        }
                    }))
                    .child(
                        div()
                            .w_7()
                            .text_xs()
                            .font_family("Menlo")
                            .text_color(theme.muted_foreground)
                            .child(format!("{slot:02}")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .truncate()
                            .when(used.is_none(), |d| d.text_color(theme.muted_foreground))
                            .child(used.clone().unwrap_or_else(|| "Empty".into())),
                    )
                    .child(
                        Button::new(("ir-import", slot as usize))
                            .xsmall()
                            .ghost()
                            .disabled(busy)
                            .icon(icon("icons/upload.svg"))
                            .tooltip("Import a WAV (or drop one on this row)")
                            .on_click(cx.listener(move |this, _, _, cx| this.pick_ir(slot, cx))),
                    )
                    .when(used.is_some(), |d| {
                        d.child(
                            Button::new(("ir-export", slot as usize))
                                .xsmall()
                                .ghost()
                                .icon(icon("icons/download.svg"))
                                .tooltip("Export as WAV")
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.export_ir(slot, cx)),
                                ),
                        )
                        .child(
                            Button::new(("ir-delete", slot as usize))
                                .xsmall()
                                .ghost()
                                .disabled(busy)
                                .icon(icon("icons/x.svg"))
                                .tooltip("Clear this slot")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.delete_ir(slot, window, cx)
                                })),
                        )
                    })
                    .into_any_element()
            })
            .collect()
    }

    fn choose_library_dir(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use as library".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(dir) = paths.first().cloned() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = library::set_dir(&dir) {
                    this.status = format!("Could not remember the folder: {e}").into();
                }
                this.library_dir = dir;
                this.library = None;
                this.show_tab(Tab::Library, cx);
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

    /// Syncs the name field, save target and effect picker with the shown preset and block.
    fn ensure_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preset) = self.presets.get(self.selected).cloned() else {
            return;
        };
        let key = (self.selected, self.block, preset.blocks[self.block].effect);
        if self.editor_key == Some(key) {
            return;
        }
        let preset_changed = self
            .editor_key
            .is_none_or(|(sel, _, _)| sel != self.selected);
        self.editor_key = Some(key);

        if preset_changed {
            self.name
                .update(cx, |s, cx| s.set_value(preset.name.clone(), window, cx));
            let targets: Vec<SharedString> = self
                .stored
                .iter()
                .filter(|p| USER_SLOTS.contains(&p.slot))
                .map(slot_label)
                .collect();
            let default = targets
                .iter()
                .position(|t| t.get(1..4).and_then(|n| n.parse().ok()) == Some(preset.slot));
            self.save_target.update(cx, |s, cx| {
                s.set_items(targets, window, cx);
                s.set_selected_index(Some(IndexPath::new(default.unwrap_or(0))), window, cx);
            });
        }

        let names: Vec<SharedString> = catalog().blocks[self.block]
            .effects
            .iter()
            .filter(|e| !e.is_user_slot())
            .map(|e| e.name.clone().into())
            .collect();
        let current = Some(IndexPath::new(preset.blocks[self.block].effect as usize));
        let select = cx.new(|cx| SelectState::new(names.clone(), current, window, cx));
        self._effect_sub = Some(cx.subscribe_in(
            &select,
            window,
            move |this, _, event: &SelectEvent<Vec<SharedString>>, _, cx| {
                let SelectEvent::Confirm(Some(name)) = event else {
                    return;
                };
                if let Some(id) = names.iter().position(|n| n == name) {
                    let key = (this.block, usize::MAX);
                    this.edit_block(Some(key), cx, |b| b.effect = id as u16);
                }
            },
        ));
        self.effect_select = Some(select);
    }

    // ---- rendering ----

    fn render_library_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let Some(items) = &self.library else {
            return Vec::new();
        };
        if items.is_empty() {
            return vec![
                div()
                    .p_3()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("No .phb files here. Export presets or choose another folder.")
                    .into_any_element(),
            ];
        }
        let current = self.presets.get(self.selected);
        items
            .iter()
            .enumerate()
            .filter(|(_, it)| {
                self.filter.is_empty() || it.name.to_lowercase().contains(&self.filter)
            })
            .map(|(n, it)| {
                let amp = it.preset.blocks[2]
                    .def(2)
                    .1
                    .map_or(String::new(), |e| e.name.clone());
                let loaded = current.is_some_and(|c| c.blocks == it.preset.blocks);
                h_flex()
                    .id(("library", n))
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .when(loaded, |d| {
                        d.bg(theme.accent).text_color(theme.accent_foreground)
                    })
                    .when(!loaded, |d| d.hover(|d| d.bg(theme.secondary_hover)))
                    .child(
                        v_flex()
                            .flex_1()
                            .overflow_hidden()
                            .child(div().text_sm().truncate().child(it.name.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .truncate()
                                    .text_color(theme.muted_foreground)
                                    .child(amp),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus.focus(window, cx);
                        if let Some(it) = this.library.as_ref().and_then(|l| l.get(n)) {
                            let (preset, name) = (it.preset.clone(), it.name.clone());
                            this.load_into_selected(preset, &name, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tab = |id: &'static str, label: &'static str, active: bool| {
            Button::new(id)
                .small()
                .flex_1()
                .label(label)
                .when(active, |b| b.primary())
                .when(!active, |b| b.ghost())
        };
        let tabs = h_flex()
            .px_3()
            .pb_2()
            .gap_1()
            .child(
                tab("tab-pedal", "Pedal", self.tab == Tab::Pedal)
                    .on_click(cx.listener(|this, _, _, cx| this.show_tab(Tab::Pedal, cx))),
            )
            .child(
                tab("tab-library", "Library", self.tab == Tab::Library)
                    .on_click(cx.listener(|this, _, _, cx| this.show_tab(Tab::Library, cx))),
            )
            .child(
                tab("tab-irs", "IRs", self.tab == Tab::Irs)
                    .on_click(cx.listener(|this, _, _, cx| this.show_tab(Tab::Irs, cx))),
            )
            .child(
                tab("tab-amp", "Amp", self.tab == Tab::Amp)
                    .on_click(cx.listener(|this, _, _, cx| this.show_tab(Tab::Amp, cx))),
            );
        let library_bar = (self.tab == Tab::Library).then(|| {
            h_flex()
                .px_3()
                .pb_2()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .child(
                            self.library_dir
                                .file_name()
                                .map_or(String::new(), |n| n.to_string_lossy().into_owned()),
                        ),
                )
                .child(
                    Button::new("library-rescan")
                        .xsmall()
                        .ghost()
                        .icon(icon("icons/refresh-cw.svg"))
                        .tooltip("Scan the folder again")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library = None;
                            this.show_tab(Tab::Library, cx);
                        })),
                )
                .child(
                    Button::new("library-dir")
                        .xsmall()
                        .ghost()
                        .icon(icon("icons/folder-open.svg"))
                        .tooltip("Choose the library folder")
                        .on_click(cx.listener(|this, _, _, cx| this.choose_library_dir(cx))),
                )
        });
        let list: Vec<_> = match self.tab {
            Tab::Pedal => self.render_preset_rows(cx),
            Tab::Library => self.render_library_rows(cx),
            Tab::Irs => self.render_ir_rows(cx),
            Tab::Amp => self.render_amp_rows(cx),
        };
        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .pt_3()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(tabs)
            .children(library_bar)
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
            .when(!self.setlist.slots.is_empty(), |d| {
                d.child(self.render_setlist(cx))
            })
    }

    fn render_preset_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        self.presets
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
                        d.child(div().size_1p5().rounded_full().bg(amber(&theme)))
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
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus.focus(window, cx);
                        this.select_preset(i, cx)
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn render_setlist(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let current = self.presets.get(self.selected).map(|p| p.slot);
        let rows = self.setlist.slots.iter().enumerate().map(|(n, &slot)| {
            let name = self
                .index_of(slot)
                .map_or("?".to_string(), |i| self.presets[i].name.clone());
            h_flex()
                .id(("setlist", n))
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .text_sm()
                .cursor_pointer()
                .when(current == Some(slot), |d| {
                    d.bg(lcd_bg(&theme)).text_color(amber(&theme))
                })
                .hover(|d| d.bg(theme.secondary_hover))
                .child(
                    div()
                        .w_5()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("{}.", n + 1)),
                )
                .child(div().flex_1().truncate().child(format!("{slot:03} {name}")))
                .child(
                    Button::new(("setlist-remove", n))
                        .xsmall()
                        .ghost()
                        .icon(icon("icons/x.svg"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_setlist(slot, cx)
                        })),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(i) = this.index_of(slot) {
                        this.focus.focus(window, cx);
                        this.select_preset(i, cx);
                    }
                }))
        });
        v_flex()
            .max_h(px(240.))
            .px_2()
            .py_2()
            .gap_1()
            .border_t_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .px_2()
                    .justify_between()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("SETLIST")
                    .child("← →"),
            )
            .child(div().id("setlist-rows").overflow_y_scroll().children(rows))
    }

    fn render_lcd(&self, preset: &Preset, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let lcd = amber(&theme);
        let dirty = self.stored.get(self.selected) != Some(preset);
        let target = self.save_target_slot(cx);
        let overwrites = target.is_some_and(|t| t != preset.slot);
        let viz = self.active_viz();
        let (level, flash) = viz.map_or((0., 0.), |v| (v.level, v.flash));
        v_flex()
            .relative()
            .gap_3()
            .px_6()
            .py_4()
            .rounded_xl()
            .bg(lcd_bg(&theme))
            .border_1()
            .border_color(lcd.opacity(0.25 + 0.75 * flash))
            .shadow(vec![BoxShadow {
                color: lcd.opacity(0.12 + 0.35 * level),
                offset: point(px(0.), px(0.)),
                blur_radius: px(24. + 48. * level),
                spread_radius: px(8. * flash),
                inset: false,
            }])
            .children(viz.map(|v| {
                div()
                    .absolute()
                    .inset_0()
                    .opacity(0.35)
                    .child(viz::scope(v.scope.clone(), lcd))
            }))
            .child(
                h_flex()
                    .gap_5()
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
                            .child(div().font_family("Menlo").text_2xl().text_color(lcd).child(preset.name.to_uppercase()))
                            .child(div().font_family("Menlo").text_xs().text_color(lcd.opacity(0.6)).child(if dirty {
                                "EDITED · NOT SAVED"
                            } else if USER_SLOTS.contains(&preset.slot) {
                                "USER PRESET"
                            } else {
                                "FACTORY PRESET"
                            })),
                    ),
            )
            .child(
                h_flex()
                    .flex_wrap().gap_2()
                    .child(div().w(px(170.)).child(Input::new(&self.name).small()))
                    .child(div().w(px(200.)).child(Select::new(&self.save_target).small().title_prefix("Save to ").menu_max_h(px(320.))))
                    .child(
                        Button::new("save")
                            .small()
                            .primary()
                            .icon(icon("icons/save.svg"))
                            .label(if overwrites { "Save (overwrite)" } else { "Save" })
                            .disabled(self.session.is_none() || target.is_none() || (!dirty && !overwrites))
                            .tooltip("Write to the selected user slot; factory presets P001-P150 are never overwritten")
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    )
                    .child(
                        Button::new("undo")
                            .small()
                            .ghost()
                            .icon(icon("icons/undo-2.svg"))
                            .tooltip("Undo (⌘Z)")
                            .disabled(!self.history_for_selected().is_some_and(|h| h.can_undo()))
                            .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                    )
                    .child(
                        Button::new("redo")
                            .small()
                            .ghost()
                            .icon(icon("icons/redo-2.svg"))
                            .tooltip("Redo (⇧⌘Z)")
                            .disabled(!self.history_for_selected().is_some_and(|h| h.can_redo()))
                            .on_click(cx.listener(|this, _, _, cx| this.redo(cx))),
                    )
                    .child(
                        Button::new("revert")
                            .small()
                            .ghost()
                            .icon(icon("icons/rotate-ccw.svg"))
                            .tooltip("Revert to the stored preset")
                            .disabled(!dirty)
                            .on_click(cx.listener(|this, _, _, cx| this.revert_to_stored(cx))),
                    )
                    .child(div().flex_1())
                    .child({
                        let slot = preset.slot;
                        let listed = self.setlist.slots.contains(&slot);
                        Button::new("setlist")
                            .small()
                            .ghost()
                            .icon(icon(if listed { "icons/list-minus.svg" } else { "icons/list-plus.svg" }))
                            .label(if listed { "In setlist" } else { "Add to setlist" })
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_setlist(slot, cx)))
                    })
                    .child(
                        Button::new("import")
                            .small()
                            .ghost()
                            .icon(icon("icons/upload.svg"))
                            .label("Import .phb")
                            .on_click(cx.listener(|this, _, _, cx| this.import_phb(cx))),
                    )
                    .child(
                        Button::new("export")
                            .small()
                            .ghost()
                            .icon(icon("icons/download.svg"))
                            .label("Export .phb")
                            .on_click(cx.listener(|this, _, _, cx| this.export_phb(cx))),
                    ),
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
        let cable = || div().w_2().flex_none().h(px(2.)).bg(theme.border);
        let count = preset.blocks.len();
        let pedals = preset.blocks.iter().enumerate().map(|(i, b)| {
            let (def, effect) = b.def(i);
            self.pedal_style
                .render(
                    pedal::Pedal {
                        index: i,
                        color: effect
                            .and_then(|e| looks::pedal(&e.name))
                            .map_or(led(i), |c| rgb(c).into()),
                        icon: BLOCK_ICONS[i],
                        kind: def.name.clone().into(),
                        effect: effect.map_or("?".to_string(), |e| e.name.clone()).into(),
                        on: b.on,
                        selected: i == self.block,
                        changed: self
                            .stored
                            .get(self.selected)
                            .is_some_and(|s| &s.blocks[i] != b),
                        band: self.active_viz().map(|v| v.bands[i * viz::BANDS / count]),
                        knobs: effect
                            .filter(|_| {
                                i == pedal::AMP_BLOCK || self.pedal_style == pedal::Style::Compact
                            })
                            .map_or(Vec::new(), |e| {
                                e.params
                                    .iter()
                                    .take(6)
                                    .map(|p| {
                                        let short: String = p.name.chars().take(4).collect();
                                        (short.to_uppercase().into(), p.fraction(b.params[p.slot]))
                                    })
                                    .collect()
                            }),
                    },
                    cx.listener(move |this, _, window, cx| {
                        this.focus.focus(window, cx);
                        this.edit_block_at(i, None, cx, |b| b.on = !b.on);
                    }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.focus.focus(window, cx);
                    this.select_block(i, cx)
                }))
        });
        // Rig layout: drive pedals into the amp head stacked on the cab, the rest on a pedalboard below.
        let mut pedals = pedals.collect::<Vec<_>>().into_iter();
        let mut next = || pedals.next().expect("9 blocks");
        // Cables and jacks sit at pedal mid-height while the rig stands on the floor line.
        let mid = px(pedal::HEIGHT / 2. - 1.);
        let rig = h_flex()
            .items_end()
            .child(jack("IN").mb(px(pedal::HEIGHT / 2. - 10.)))
            .child(cable().w_6().mb(mid))
            .child(next())
            .child(cable().w_4().mb(mid))
            .child(next())
            .child(cable().w_10().mb(mid))
            .child(v_flex().gap_0p5().child(next()).child(next()));
        let mut board = h_flex()
            .items_center()
            .px_5()
            .py_4()
            .rounded_xl()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .child(jack("FROM CAB"))
            .child(cable().w_4());
        for p in pedals {
            board = board.child(p).child(cable().w_4());
        }
        // Scrolls sideways when the rig does not fit (narrow window, advanced panel open).
        div()
            .id("chain")
            .flex()
            .w_full()
            .overflow_x_scroll()
            .pb_2()
            .child(
                v_flex()
                    .flex_none()
                    .min_w_full()
                    .items_center()
                    .gap_5()
                    .child(rig)
                    .child(board.child(jack("OUT"))),
            )
    }

    fn render_knob(
        &self,
        p: &ParamDef,
        raw: u16,
        changed: bool,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let fraction = p.fraction(raw);
        let slot = p.slot;
        let span = (p.max - p.min) as f32;
        v_flex()
            .items_center()
            .gap_1()
            .w(px(96.))
            .child(
                div()
                    .id(("knob", slot))
                    .cursor_ns_resize()
                    .child(knob::face(
                        fraction,
                        color,
                        theme.muted,
                        theme.secondary_active,
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, _| {
                            this.history().split();
                            this.knob_drag =
                                this.param_value(slot).map(|v| (slot, e.position.y, v));
                        }),
                    )
                    .on_drag(KnobDrag(slot), |_, _, _, cx| cx.new(|_| NoPreview))
                    .on_drag_move(
                        cx.listener(move |this, e: &DragMoveEvent<KnobDrag>, _, cx| {
                            let Some((s, y0, v0)) = this.knob_drag else {
                                return;
                            };
                            if s != e.drag(cx).0 {
                                return;
                            }
                            let delta = f32::from(y0 - e.event.position.y) / KNOB_TRAVEL * span;
                            this.set_param(s, v0 + delta.round() as i32, cx);
                        }),
                    )
                    .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                        let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
                        if dy.abs() >= 1. {
                            let step = if dy > 0. { 1 } else { -1 };
                            if let Some(v) = this.param_value(slot) {
                                this.set_param(slot, v + step, cx);
                            }
                        }
                    })),
            )
            .child(
                div()
                    .text_sm()
                    .font_family("Menlo")
                    .when(changed, |d| d.text_color(amber(&theme)))
                    .child(p.format(raw)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(p.name.clone()),
            )
            .into_any_element()
    }

    /// What differs from the stored preset, when anything does.
    fn render_changes(&self, preset: &Preset, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        const SHOWN: usize = 12;
        let theme = cx.theme().clone();
        let lines = self.stored.get(self.selected)?.diff(preset);
        if lines.is_empty() {
            return None;
        }
        let more = lines.len().saturating_sub(SHOWN);
        Some(
            v_flex()
                .gap_1()
                .px_5()
                .py_4()
                .rounded_xl()
                .border_1()
                .border_color(Hsla::from(rgb(LCD_TEXT)).opacity(0.3))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(LCD_TEXT))
                        .child(format!("CHANGES SINCE SAVED ({})", lines.len())),
                )
                .children(
                    lines
                        .into_iter()
                        .take(SHOWN)
                        .map(|l| div().text_sm().font_family("Menlo").child(l)),
                )
                .when(more > 0, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("and {more} more")),
                    )
                }),
        )
    }

    fn render_editor(&self, preset: &Preset, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let block = &preset.blocks[self.block];
        let (def, effect) = block.def(self.block);
        let color = led(self.block);
        let stored = self
            .stored
            .get(self.selected)
            .map(|s| &s.blocks[self.block])
            .filter(|s| s.effect == block.effect);
        let knobs: Vec<_> = effect
            .map(|e| &e.params[..])
            .unwrap_or_default()
            .iter()
            .map(|p| {
                let changed = stored.is_some_and(|s| s.params[p.slot] != block.params[p.slot]);
                self.render_knob(p, block.params[p.slot], changed, color, cx)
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
                                this.edit_block(None, cx, |b| b.on = on);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_4()
                    .justify_center()
                    .children(knobs),
            )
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
                .min_w_0()
                .h_full()
                .when_some(self.active_viz(), |d, v| {
                    let glow = 0.07 * v.level + 0.05 * v.flash;
                    let l = if theme.is_dark() {
                        0.03 + glow
                    } else {
                        0.98 - glow
                    };
                    d.bg(hsla(v.hue, 0.7, l, 1.))
                })
                .child(
                    v_flex()
                        .id("main")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p_6()
                        .gap_5()
                        .child(self.render_lcd(&preset, cx))
                        .child(self.render_chain(&preset, cx))
                        .children(self.active_viz().map(|v| viz::spectrum(v.bands, v.hue)))
                        .child(self.render_editor(&preset, cx))
                        .children(self.render_changes(&preset, cx)),
                )
                .child(
                    h_flex()
                        .px_6()
                        .py_2()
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
        v_flex()
            .key_context("Studio")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &NextPreset, _, cx| this.step_preset(1, cx)))
            .on_action(cx.listener(|this, _: &PrevPreset, _, cx| this.step_preset(-1, cx)))
            .on_action(cx.listener(|this, _: &NextInSetlist, _, cx| this.step_setlist(1, cx)))
            .on_action(cx.listener(|this, _: &PrevInSetlist, _, cx| this.step_setlist(-1, cx)))
            .on_action(cx.listener(|this, _: &ToggleTuner, _, cx| this.toggle_tuner(cx)))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                this.shortcuts_open = false;
                this.close_tuner(cx);
            }))
            .on_action(
                cx.listener(|this, _: &shortcuts::ShowPedal, _, cx| this.show_tab(Tab::Pedal, cx)),
            )
            .on_action(cx.listener(|this, _: &shortcuts::ShowLibrary, _, cx| {
                this.show_tab(Tab::Library, cx)
            }))
            .on_action(
                cx.listener(|this, _: &shortcuts::ShowIrs, _, cx| this.show_tab(Tab::Irs, cx)),
            )
            .on_action(
                cx.listener(|this, _: &shortcuts::ShowAmp, _, cx| this.show_tab(Tab::Amp, cx)),
            )
            .on_action(cx.listener(|this, _: &shortcuts::FocusSearch, window, cx| {
                this.show_tab(Tab::Pedal, cx);
                this.search.update(cx, |s, cx| s.focus(window, cx));
            }))
            .on_action(cx.listener(|this, _: &shortcuts::Save, _, cx| this.save(cx)))
            .on_action(cx.listener(|this, _: &shortcuts::ImportPreset, _, cx| this.import_phb(cx)))
            .on_action(cx.listener(|this, _: &shortcuts::ExportPreset, _, cx| this.export_phb(cx)))
            .on_action(
                cx.listener(|this, _: &shortcuts::ToggleMonitor, _, cx| this.toggle_monitor(cx)),
            )
            .on_action(cx.listener(|this, _: &shortcuts::ToggleMacAmp, _, cx| {
                this.set_mac_amp(!this.rig.is_on(), cx)
            }))
            .on_action(cx.listener(|this, _: &shortcuts::ToggleShortcuts, _, cx| {
                this.shortcuts_open = !this.shortcuts_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, a: &shortcuts::ToggleBlock, window, cx| {
                if shortcuts::yield_to_text(&[&this.search, &this.name], window, cx) {
                    return;
                }
                this.edit_block_at(a.0, None, cx, |b| b.on = !b.on);
            }))
            .on_action(cx.listener(|this, _: &shortcuts::Quit, _, cx| this.quit(cx)))
            .relative()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.render_toolbar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_sidebar(cx))
                    .child(main)
                    .when(self.advanced, |d| d.child(self.render_advanced(cx))),
            )
            .when_some(self.tuner.as_ref(), |d, t| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(hsla(0., 0., 0., 0.6))
                        .child(self.render_tuner(t, cx)),
                )
            })
            .when(self.shortcuts_open, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(hsla(0., 0., 0., 0.6))
                        .child(self.render_shortcuts(cx)),
                )
            })
    }
}

fn main() {
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        shortcuts::bind(cx);
        cx.set_menus(shortcuts::menus());
        cx.on_action(|_: &shortcuts::Quit, cx| cx.quit());
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1240.), px(820.)), cx)),
            window_min_size: Some(size(px(760.), px(520.))),
            titlebar: Some(TitlebarOptions {
                title: Some("dnafx studio".into()),
                traffic_light_position: Some(point(px(16.), px((TOOLBAR_HEIGHT - 14.) / 2.))),
                ..TitleBar::title_bar_options()
            }),
            ..TitleBar::window_options()
        };
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let monitor = args.iter().any(|a| a == "--monitor");
        let backup = args.into_iter().find(|a| a != "--monitor").map(Into::into);
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                let mut studio = Studio::new(backup, window, cx);
                if monitor {
                    studio.toggle_monitor(cx);
                }
                studio
            })
        })
        .detach_and_log_err(cx);
    });
}

impl TunerView {
    /// Takes one pitch reading: smooths small changes, holds the last note through short gaps.
    fn listen(&mut self, hz: Option<f32>) {
        match (hz, self.hz) {
            (Some(new), Some(old)) if (1200. * (new / old).log2()).abs() < 50. => {
                self.hz = Some(old * 0.7 + new * 0.3);
                self.misses = 0;
            }
            (Some(new), _) => {
                self.hz = Some(new);
                self.misses = 0;
            }
            (None, _) => {
                self.misses += 1;
                if self.misses > 15 {
                    self.hz = None;
                }
            }
        }
    }
}

/// What the pedal gets for a block: AMP and CAB off while the Mac amp plays instead.
fn live_block(index: usize, block: &Block, mac_amp: bool) -> Block {
    let mut live = block.clone();
    if mac_amp && [macamp::PEDAL_AMP_BLOCK, CAB_BLOCK].contains(&index) {
        live.on = false;
    }
    live
}

/// A block the pedal reports, taken into the app's preset: while the Mac amp plays, AMP and
/// CAB are off only on the pedal, so their on/off stays what the app has.
fn from_pedal(index: usize, mut block: Block, ours: &Block, mac_amp: bool) -> Block {
    if mac_amp && [macamp::PEDAL_AMP_BLOCK, CAB_BLOCK].contains(&index) {
        block.on = ours.on;
    }
    block
}

#[cfg(test)]
mod tests {
    use super::{Block, CAB_BLOCK, CAB_USER_BASE, SCRATCH_SLOT, from_pedal, live_block, macamp};
    use dnafx::catalog::catalog;

    #[test]
    fn mac_amp_bypasses_only_amp_and_cab_on_the_wire() {
        let on = Block {
            on: true,
            effect: 1,
            params: vec![],
        };
        assert!(!live_block(macamp::PEDAL_AMP_BLOCK, &on, true).on);
        assert!(!live_block(CAB_BLOCK, &on, true).on);
        assert!(live_block(CAB_BLOCK, &on, false).on);
        assert!(live_block(0, &on, true).on);

        // The pedal's echo of the bypass doesn't reach the preset.
        let echo = live_block(CAB_BLOCK, &on, true);
        assert_eq!(from_pedal(CAB_BLOCK, echo.clone(), &on, true), on);
        assert!(!from_pedal(CAB_BLOCK, echo, &on, false).on);
        let off = Block {
            on: false,
            ..on.clone()
        };
        assert!(!from_pedal(0, off, &on, true).on);
    }

    #[test]
    fn try_switches_the_cab_to_the_scratch_slot() {
        let cab = &catalog().blocks[CAB_BLOCK];
        assert_eq!(cab.name, "CAB");
        let user: Vec<u16> = (0..cab.effects.len() as u16)
            .filter(|&id| cab.effect(id).is_some_and(|e| e.is_user_slot()))
            .collect();
        assert_eq!(user.first(), Some(&(CAB_USER_BASE + 1)));
        assert_eq!(user.last(), Some(&(CAB_USER_BASE + SCRATCH_SLOT as u16)));
    }
}
