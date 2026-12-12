//! Stack and Quick Add windows.

use tauri::{AppHandle, Emitter, Manager};

pub fn show_stack(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("stack") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn show_quick_add(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("quickadd") {
        // Center on the monitor under the cursor (the active screen).
        if let Ok(pos) = app.cursor_position() {
            if let Ok(Some(m)) = app.monitor_from_point(pos.x, pos.y) {
                if let Ok(size) = w.outer_size() {
                    let mp = m.position();
                    let ms = m.size();
                    let x = mp.x + (ms.width as i32 - size.width as i32) / 2;
                    let y = mp.y + (ms.height as i32 - size.height as i32) / 3;
                    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
                }
            }
        }
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("quickadd", "quickadd-shown", ());
    }
}

pub fn hide_quick_add(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("quickadd") {
        let _ = w.hide();
    }
}
