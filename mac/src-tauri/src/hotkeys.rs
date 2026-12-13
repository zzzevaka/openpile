//! System-wide hotkeys: one per action, chosen in Settings.

use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

use crate::state::{lock, AppState};
use crate::{capture, windows};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Stack,
    Note,
    Screenshot,
    Voice,
}

impl Action {
    pub const ALL: [Action; 4] = [Action::Stack, Action::Note, Action::Screenshot, Action::Voice];

    fn default_key(self) -> Shortcut {
        let code = match self {
            Action::Stack => Code::Space,
            Action::Note => Code::KeyT,
            Action::Screenshot => Code::KeyS,
            Action::Voice => Code::KeyR,
        };
        Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), code)
    }

    fn setting(self) -> &'static str {
        match self {
            Action::Stack => "hotkey_stack",
            Action::Note => "hotkey_note",
            Action::Screenshot => "hotkey_screenshot",
            Action::Voice => "hotkey_voice",
        }
    }

    fn run(self, app: &AppHandle) {
        match self {
            Action::Stack => windows::show_stack(app),
            Action::Note => windows::show_quick_add(app),
            Action::Screenshot => capture::start_screenshot(app),
            Action::Voice => capture::toggle_recording(app),
        }
    }
}

/// The hotkey of every action, in the order of `Action::ALL`; None: turned off.
pub type Hotkeys = [Option<Shortcut>; 4];

/// From the settings; an unreadable one falls back to the default.
pub fn load(storage: &putonstack_storage::Storage) -> Hotkeys {
    Action::ALL.map(|a| match storage.get_setting(a.setting()).ok().flatten().as_deref() {
        Some("") => None,
        Some(keys) => Some(keys.parse().unwrap_or_else(|_| a.default_key())),
        None => Some(a.default_key()),
    })
}

/// A key was pressed anywhere in the system.
pub fn pressed(app: &AppHandle, shortcut: &Shortcut) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let action = lock(&state.hotkeys).iter().position(|h| h.as_ref() == Some(shortcut)).map(|i| Action::ALL[i]);
    if let Some(action) = action {
        action.run(app);
    }
}

/// Turns all hotkeys on, or off while a new one is being chosen: pressing an
/// existing combination must then reach the Settings page.
pub fn listen(app: &AppHandle, on: bool) {
    app.state::<AppState>().hotkeys_off.store(!on, Ordering::SeqCst);
    let shortcuts = app.global_shortcut();
    if let Err(e) = shortcuts.unregister_all() {
        tracing::warn!("hotkeys not released: {e}");
    }
    if on {
        let keys = *lock(&app.state::<AppState>().hotkeys);
        for key in keys.into_iter().flatten() {
            if let Err(e) = shortcuts.register(key) {
                tracing::warn!("hotkey {key} not registered: {e}");
            }
        }
    }
}

/// The Stack window has lost the focus or is closed: nobody is choosing a hotkey any
/// more, even if its page did not say so.
pub fn window_left(app: &AppHandle) {
    if app.try_state::<AppState>().is_some_and(|s| s.hotkeys_off.load(Ordering::SeqCst)) {
        listen(app, true);
    }
}

#[derive(Serialize)]
pub struct Hotkey {
    action: Action,
    /// "control+alt+KeyT", or None if turned off.
    keys: Option<String>,
    default: String,
}

pub fn list(app: &AppHandle) -> Vec<Hotkey> {
    let keys = *lock(&app.state::<AppState>().hotkeys);
    std::iter::zip(Action::ALL, keys)
        .map(|(action, k)| Hotkey { action, keys: k.map(|k| k.to_string()), default: action.default_key().to_string() })
        .collect()
}

/// Changes one hotkey; None turns it off. The error is a message code.
pub fn set(app: &AppHandle, action: Action, keys: Option<&str>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut all = *lock(&state.hotkeys);
    let key = keys.map(|k| check(&all, action, k)).transpose()?;
    if let Some(key) = key {
        // Does the system accept it? `listen` registers it for good.
        let shortcuts = app.global_shortcut();
        if !shortcuts.is_registered(key) {
            shortcuts.register(key).map_err(|_| "hotkey_busy")?;
        }
    }
    all[action as usize] = key;
    save(app, all)
}

pub fn reset(app: &AppHandle) -> Result<(), String> {
    save(app, Action::ALL.map(|a| Some(a.default_key())))
}

fn save(app: &AppHandle, all: Hotkeys) -> Result<(), String> {
    let state = app.state::<AppState>();
    for (action, key) in std::iter::zip(Action::ALL, all) {
        let value = key.map(|k| k.to_string()).unwrap_or_default();
        state.storage.set_setting(action.setting(), &value).map_err(|e| e.to_string())?;
    }
    *lock(&state.hotkeys) = all;
    listen(app, true);
    show_in_menu(app);
    let _ = app.emit("hotkeys-changed", ());
    Ok(())
}

/// Parses a combination and refuses those that would get in the way.
fn check(all: &Hotkeys, action: Action, keys: &str) -> Result<Shortcut, String> {
    let key: Shortcut = keys.parse().map_err(|_| "hotkey_invalid")?;
    let strong = key.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER);
    if !strong && !is_function_key(key.key) {
        return Err("hotkey_modifier".into()); // typing would trigger it
    }
    if key.mods == Modifiers::SUPER {
        return Err("hotkey_system".into()); // ⌘C, ⌘Q… would stop working in every app
    }
    let taken = std::iter::zip(Action::ALL, all).any(|(a, k)| a != action && k.as_ref() == Some(&key));
    if taken { Err("hotkey_taken".into()) } else { Ok(key) }
}

fn is_function_key(code: Code) -> bool {
    let name = code.to_string();
    name.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok())
}

/// The combinations beside the items of the menu-bar menu.
pub fn show_in_menu(app: &AppHandle) {
    let state = app.state::<AppState>();
    let keys = *lock(&state.hotkeys);
    let Some(items) = lock(&state.tray).clone() else { return };
    let _ = app.run_on_main_thread(move || {
        for (item, key) in std::iter::zip([&items.show, &items.add, &items.shot, &items.record], keys) {
            let _ = item.set_accelerator(key.map(|k| k.to_string()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_kept_until_changed_and_can_be_turned_off() {
        let d = tempfile::tempdir().unwrap();
        let s = putonstack_storage::Storage::open(&d.path().join("db.sqlite")).unwrap();
        let defaults = Action::ALL.map(|a| Some(a.default_key()));
        assert_eq!(load(&s), defaults);
        s.set_setting("hotkey_note", "alt+shift+KeyN").unwrap();
        s.set_setting("hotkey_voice", "").unwrap();
        s.set_setting("hotkey_stack", "nonsense").unwrap();
        let keys = load(&s);
        assert_eq!(keys[1], Some(Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyN)));
        assert_eq!(keys[3], None);
        assert_eq!(keys[0], defaults[0]);
        for key in defaults.into_iter().flatten() {
            assert_eq!(key.to_string().parse::<Shortcut>().unwrap(), key, "what is stored can be read");
        }
    }

    #[test]
    fn refuses_combinations_that_get_in_the_way() {
        let all = Action::ALL.map(|a| Some(a.default_key()));
        let check = |keys: &str| check(&all, Action::Note, keys).map(|_| ());
        assert_eq!(check("control+alt+KeyT"), Ok(()), "its own one");
        assert_eq!(check("super+shift+KeyN"), Ok(()));
        assert_eq!(check("F6"), Ok(()));
        assert_eq!(check("control+alt+KeyS"), Err("hotkey_taken".into()));
        assert_eq!(check("KeyN"), Err("hotkey_modifier".into()));
        assert_eq!(check("shift+KeyN"), Err("hotkey_modifier".into()));
        assert_eq!(check("super+KeyC"), Err("hotkey_system".into()));
        assert_eq!(check("control+"), Err("hotkey_invalid".into()));
    }
}
