//! Keyboard shortcuts: one table drives the key bindings, the menu bar and the cheat sheet.

use crate::{
    CloseOverlay, NextInSetlist, NextPreset, PrevInSetlist, PrevPreset, Redo, ToggleTuner, Undo,
};
use dnafx::catalog::catalog;
use gpui_kit::base::input::InputState;
use gpui_kit::*;
use serde::Deserialize;
use std::rc::Rc;

actions!(
    studio,
    [
        ShowPedal,
        ShowLibrary,
        ShowIrs,
        ShowAmp,
        FocusSearch,
        Save,
        ImportPreset,
        ExportPreset,
        ToggleMonitor,
        ToggleMacAmp,
        ToggleShortcuts,
        Quit
    ]
);

/// Turns effect block n (0-8, FX/COMP to REVERB) on or off.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = studio, no_json)]
pub struct ToggleBlock(pub usize);

/// Key context of the main view.
pub const CONTEXT: &str = "Studio";

pub struct Shortcut {
    pub keys: &'static str,
    pub label: SharedString,
    /// Menu bar menu and cheat sheet group; empty for extra keys of an action listed elsewhere.
    pub menu: &'static str,
    pub action: Box<dyn Action>,
}

pub const MENUS: [&str; 4] = ["File", "Edit", "View", "Pedal"];

fn s(keys: &'static str, label: &str, menu: &'static str, action: impl Action) -> Shortcut {
    Shortcut {
        keys,
        label: label.to_string().into(),
        menu,
        action: Box::new(action),
    }
}

pub fn all() -> Vec<Shortcut> {
    const BLOCK_KEYS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
    let mut list = vec![
        s("cmd-s", "Save preset", "File", Save),
        s("cmd-o", "Import .phb…", "File", ImportPreset),
        s("cmd-e", "Export .phb…", "File", ExportPreset),
        s("cmd-z", "Undo", "Edit", Undo),
        s("cmd-shift-z", "Redo", "Edit", Redo),
        s("cmd-f", "Search presets", "Edit", FocusSearch),
        s("cmd-1", "Pedal", "View", ShowPedal),
        s("cmd-2", "Library", "View", ShowLibrary),
        s("cmd-3", "IRs", "View", ShowIrs),
        s("cmd-4", "Amp", "View", ShowAmp),
        s("cmd-t", "Tuner", "View", ToggleTuner),
        s("cmd-/", "Keyboard shortcuts", "View", ToggleShortcuts),
        s("escape", "Close tuner or shortcuts", "", CloseOverlay),
        s("cmd-shift-m", "Monitor on/off", "Pedal", ToggleMonitor),
        s("cmd-shift-a", "Mac amp on/off", "Pedal", ToggleMacAmp),
        s("down", "Next preset", "Pedal", NextPreset),
        s("up", "Previous preset", "Pedal", PrevPreset),
        s("right", "Next in setlist", "Pedal", NextInSetlist),
        s("left", "Previous in setlist", "Pedal", PrevInSetlist),
        // Page turner foot switches send PageDown/PageUp.
        s("pagedown", "Next in setlist", "", NextInSetlist),
        s("pageup", "Previous in setlist", "", PrevInSetlist),
    ];
    list.extend(
        catalog()
            .blocks
            .iter()
            .zip(BLOCK_KEYS)
            .enumerate()
            .map(|(i, (b, key))| s(key, &format!("{} on/off", b.name), "Pedal", ToggleBlock(i))),
    );
    list
}

/// Keys without ⌘, ⌃ or ⌥: they type text, so they act only when no text field has focus.
pub fn is_plain(keys: &str) -> bool {
    !["cmd-", "ctrl-", "alt-"].iter().any(|m| keys.contains(m))
}

/// For plain-key actions: when one of `fields` has focus, hands the key on to it and returns
/// true, so the handler does nothing and the key types.
pub fn yield_to_text(fields: &[&Entity<InputState>], window: &Window, cx: &mut App) -> bool {
    let typing = fields.iter().any(|f| f.focus_handle(cx).is_focused(window));
    if typing {
        cx.propagate();
    }
    typing
}

/// Keys as macOS shows them, e.g. "cmd-shift-m" as "⇧⌘M".
pub fn glyphs(keys: &str) -> String {
    let mut parts: Vec<&str> = keys.split('-').collect();
    // "cmd--" would be the minus key; none of ours use it.
    let key = parts.pop().unwrap_or_default();
    let mut out = String::new();
    for (name, glyph) in [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")] {
        if parts.contains(&name) {
            out.push_str(glyph);
        }
    }
    out.push_str(&match key {
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "escape" => "Esc".into(),
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDn".into(),
        k => k.to_uppercase(),
    });
    out
}

pub fn bind(cx: &mut App) {
    let context = Rc::new(KeyBindingContextPredicate::parse(CONTEXT).unwrap());
    let mut bindings: Vec<KeyBinding> = all()
        .into_iter()
        .map(|s| {
            KeyBinding::load(s.keys, s.action, Some(context.clone()), false, None, cx)
                .expect("valid keystroke")
        })
        .collect();
    // Quit works everywhere, also with the cheat sheet or a dialog open.
    bindings.push(KeyBinding::new("cmd-q", Quit, None));
    cx.bind_keys(bindings);
}

/// The menu bar. Plain keys stay out of it: macOS would take them from text fields.
pub fn menus() -> Vec<Menu> {
    let list = all();
    let mut menus = vec![Menu {
        name: "dnafx studio".into(),
        items: vec![
            MenuItem::action("Keyboard Shortcuts", ToggleShortcuts),
            MenuItem::separator(),
            MenuItem::action("Quit dnafx studio", Quit),
        ],
        disabled: false,
    }];
    menus.extend(MENUS.map(|name| {
        Menu {
            name: name.into(),
            items: list
                .iter()
                .filter(|s| s.menu == name && !is_plain(s.keys))
                .map(|s| MenuItem::Action {
                    name: s.label.clone(),
                    action: s.action.boxed_clone(),
                    os_action: None,
                    checked: false,
                    disabled: false,
                })
                .collect(),
            disabled: false,
        }
    }));
    menus
}

#[cfg(test)]
mod tests {
    use super::{CONTEXT, MENUS, ToggleBlock, all, bind, glyphs, is_plain, menus, yield_to_text};
    use gpui_kit::base::input::InputState;
    use gpui_kit::component::input::Input;
    use gpui_kit::prelude::*;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        Context, Entity, FocusHandle, Keystroke, MenuItem, Render, TestAppContext, Window, div,
    };

    #[test]
    fn every_key_is_unique_and_parses() {
        let list = all();
        let mut keys: Vec<_> = list.iter().map(|s| s.keys).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), list.len());
        for s in &list {
            assert!(Keystroke::parse(s.keys).is_ok(), "{}", s.keys);
            assert!(s.menu.is_empty() || MENUS.contains(&s.menu), "{}", s.menu);
        }
        // One key per effect block, in pedal order.
        let blocks: Vec<_> = list
            .iter()
            .filter(|s| s.action.partial_eq(&ToggleBlock(0)))
            .collect();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].keys, "1");
        assert_eq!(
            list.iter().filter(|s| s.label.ends_with(" on/off")).count(),
            9 + 2
        );
    }

    #[test]
    fn plain_keys_stay_out_of_the_menu_bar() {
        assert!(is_plain("1") && is_plain("down") && is_plain("escape"));
        assert!(!is_plain("cmd-1") && !is_plain("cmd-shift-a"));
        let menus = menus();
        let names: Vec<String> = menus
            .iter()
            .flat_map(|m| &m.items)
            .filter_map(|i| match i {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect();
        assert!(names.contains(&"Mac amp on/off".to_string()));
        assert!(names.contains(&"Quit dnafx studio".to_string()));
        assert!(
            !names
                .iter()
                .any(|n| n == "Next preset" || n == "REVERB on/off")
        );
    }

    #[test]
    fn glyphs_read_like_macos_menus() {
        assert_eq!(glyphs("cmd-shift-m"), "⇧⌘M");
        assert_eq!(glyphs("cmd-/"), "⌘/");
        assert_eq!(glyphs("pagedown"), "PgDn");
        assert_eq!(glyphs("down"), "↓");
        assert_eq!(glyphs("7"), "7");
    }

    struct Keys {
        field: Entity<InputState>,
        focus: FocusHandle,
        toggled: Vec<usize>,
    }

    impl Render for Keys {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context(CONTEXT)
                .track_focus(&self.focus)
                .size_full()
                .on_action(cx.listener(|this, a: &ToggleBlock, window, cx| {
                    if !yield_to_text(&[&this.field], window, cx) {
                        this.toggled.push(a.0);
                    }
                }))
                .child(Input::new(&self.field).id("text").w_64())
        }
    }

    #[gpui_kit::test]
    fn digits_toggle_blocks_but_type_in_text_fields(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            bind(cx);
        });
        let window = cx.add_window(|window, cx| Keys {
            field: cx.new(|cx| InputState::new(window, cx)),
            focus: cx.focus_handle(),
            toggled: vec![],
        });
        let focus = window.read_with(cx, |view, _| view.focus.clone()).unwrap();
        let toggled =
            |cx: &mut TestAppContext| window.read_with(cx, |v, _| v.toggled.clone()).unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.focus(&focus, cx);
            window.render_frame(cx);
            window.press("3", cx);
        })
        .unwrap();
        assert_eq!(toggled(cx), [2]);
        cx.update_window(window.into(), |_, window, cx| {
            window.click("text", cx);
            window.press("3", cx);
            window.render_frame(cx);
            assert_eq!(window.find("text").value(), Some("3"));
        })
        .unwrap();
        assert_eq!(toggled(cx), [2]);
    }
}
