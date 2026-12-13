//! Stack, Quick Add and recording windows.

use tauri::{AppHandle, Emitter, Manager};

pub fn show_stack(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("stack") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Places a floating window on the monitor under the cursor (the active screen).
fn place_on_active_screen(app: &AppHandle, w: &tauri::WebviewWindow) {
    let Ok(pos) = app.cursor_position() else { return };
    let Ok(Some(m)) = app.monitor_from_point(pos.x, pos.y) else { return };
    let Ok(size) = w.outer_size() else { return };
    let mp = m.position();
    let ms = m.size();
    let x = mp.x + (ms.width as i32 - size.width as i32) / 2;
    let y = mp.y + (ms.height as i32 - size.height as i32) / 3;
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
}

/// Opens the Stack window on the settings view.
pub fn show_settings(app: &AppHandle) {
    show_stack(app);
    let _ = app.emit_to("stack", "open-settings", ());
}

/// Shows one of the small floating windows and tells its page.
fn show_floating(app: &AppHandle, label: &str, shown_event: &str) {
    if let Some(w) = app.get_webview_window(label) {
        place_on_active_screen(app, &w);
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to(label, shown_event, ());
    }
}

fn hide(app: &AppHandle, label: &str) {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.hide();
    }
}

pub fn show_quick_add(app: &AppHandle) {
    show_floating(app, "quickadd", "quickadd-shown");
}

pub fn hide_quick_add(app: &AppHandle) {
    hide(app, "quickadd");
}

/// Dialog after a screenshot: optional comment, typed or dictated.
pub fn show_comment(app: &AppHandle) {
    show_floating(app, "comment", "comment-shown");
}

pub fn hide_comment(app: &AppHandle) {
    hide(app, "comment");
}

/// Small always-on-top panel while recording: timer, level, save / cancel.
/// Unlike Quick Add it stays open when focus moves to another app.
pub fn show_recorder(app: &AppHandle) {
    show_floating(app, "recorder", "recorder-shown");
}

pub fn hide_recorder(app: &AppHandle) {
    hide(app, "recorder");
}
