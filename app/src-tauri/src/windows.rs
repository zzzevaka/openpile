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

pub fn show_quick_add(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("quickadd") {
        place_on_active_screen(app, &w);
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("quickadd", "quickadd-shown", ());
    }
}

/// Dialog after a screenshot: optional comment, typed or dictated.
pub fn show_comment(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("comment") {
        place_on_active_screen(app, &w);
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("comment", "comment-shown", ());
    }
}

pub fn hide_comment(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("comment") {
        let _ = w.hide();
    }
}

/// Small always-on-top panel while recording: timer, level, save / cancel.
/// Unlike Quick Add it stays open when focus moves to another app.
pub fn show_recorder(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("recorder") {
        place_on_active_screen(app, &w);
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("recorder", "recorder-shown", ());
    }
}

pub fn hide_recorder(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("recorder") {
        let _ = w.hide();
    }
}

pub fn hide_quick_add(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("quickadd") {
        let _ = w.hide();
    }
}
