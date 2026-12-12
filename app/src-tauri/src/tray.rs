//! Menu-bar icon: menu, queue counter, recording timer.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::{AppState, TrayItems};
use crate::{capture, i18n, windows};

/// After any item change: tell the UI and refresh the tray.
pub fn notify_changed(app: &AppHandle, id: Option<&str>) {
    let _ = app.emit("items-changed", id);
    refresh_tray(app);
}

/// Safe from any thread. Menu and tray calls are posted to the main thread
/// without waiting, and no lock is held across them: a worker thread that held
/// the tray lock while `set_text` waited for the main thread, while the main
/// thread waited for that lock (tray click), froze the whole app.
pub fn refresh_tray(app: &AppHandle) {
    let state = app.state::<AppState>();
    let pending = state.storage.pending_count().unwrap_or(0);
    let recording = state.recorder.elapsed_secs();
    let text = i18n::tray_text(state.lang());
    let items = state.tray.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // All labels every time: cheap, and a language switch needs no extra path.
        if let Some(t) = items {
            let _ = t.show.set_text(text.show);
            let _ = t.add.set_text(text.add);
            let _ = t.shot.set_text(text.shot);
            let _ = t.record.set_text(if recording.is_some() { text.stop } else { text.record });
            let _ = t.queue.set_text(text.queue.replace("{n}", &pending.to_string()));
            let _ = t.settings.set_text(text.settings);
            let _ = t.quit.set_text(text.quit);
        }
        if let Some(tray) = handle.tray_by_id("main") {
            let title = match recording {
                Some(s) => Some(format!("● {}:{:02}", s / 60, s % 60)),
                None if pending > 0 => Some("•".to_string()),
                None => None,
            };
            let _ = tray.set_title(title);
        }
    });
    let _ = app.emit("status-changed", ());
}

pub fn build_tray(app: &AppHandle) -> tauri::Result<TrayItems> {
    let text = i18n::tray_text(app.state::<AppState>().lang());
    let show = MenuItem::with_id(app, "stack", text.show, true, Some("Ctrl+Alt+Space"))?;
    let add = MenuItem::with_id(app, "add", text.add, true, Some("Ctrl+Alt+T"))?;
    let shot = MenuItem::with_id(app, "shot", text.shot, true, Some("Ctrl+Alt+S"))?;
    let record = MenuItem::with_id(app, "record", text.record, true, Some("Ctrl+Alt+R"))?;
    let queue = MenuItem::with_id(app, "queue", text.queue.replace("{n}", "0"), false, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", text.settings, true, Some("Cmd+,"))?;
    let quit = MenuItem::with_id(app, "quit", text.quit, true, Some("Cmd+Q"))?;
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &add,
            &shot,
            &record,
            &PredefinedMenuItem::separator(app)?,
            &queue,
            &PredefinedMenuItem::separator(app)?,
            &settings,
            &quit,
        ],
    )?;
    TrayIconBuilder::with_id("main")
        .icon_templated(tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "stack" => windows::show_stack(app),
            "add" => windows::show_quick_add(app),
            "shot" => capture::start_screenshot(app),
            "record" => capture::toggle_recording(app),
            "settings" => windows::show_settings(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(TrayItems { show, add, shot, record, queue, settings, quit })
}
