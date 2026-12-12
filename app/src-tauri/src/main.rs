// App wiring only: plugins, setup, window events. Logic lives in the modules below.

mod agents;
mod capture;
mod cleanup;
mod commands;
mod i18n;
mod pipeline;
mod reminders;
mod state;
mod theme;
mod tray;
mod windows;
mod worker;

use std::sync::Arc;

use putonstack_ai::Ai;
use putonstack_storage::Storage;
use tauri::{Manager, RunEvent, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use state::{lock, AppState};

fn main() -> std::process::ExitCode {
    if std::env::args().nth(1).as_deref() == Some(agents::MCP_ARG) {
        return agents::serve();
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,putonstack=debug".into()),
        )
        .init();

    let ctrl_alt = Some(Modifiers::CONTROL | Modifiers::ALT);
    let sc_stack = Shortcut::new(ctrl_alt, Code::Space);
    let sc_add = Shortcut::new(ctrl_alt, Code::KeyT);
    let sc_shot = Shortcut::new(ctrl_alt, Code::KeyS);
    let sc_rec = Shortcut::new(ctrl_alt, Code::KeyR);

    let app = tauri::Builder::default()
        // First plugin: a second launch must not start its own worker and model processes
        // (it would also kill the first instance's runtimes via the pid files).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| windows::show_stack(app)))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, sc, ev| {
                    if ev.state() != ShortcutState::Pressed {
                        return;
                    }
                    if sc == &sc_stack {
                        windows::show_stack(app);
                    } else if sc == &sc_add {
                        windows::show_quick_add(app);
                    } else if sc == &sc_shot {
                        capture::start_screenshot(app);
                    } else if sc == &sc_rec {
                        capture::toggle_recording(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            state::clear_staging(&data_dir);
            let storage = Arc::new(Storage::open(&data_dir.join("putonstack.sqlite"))?);
            let recovered = storage.recover_jobs()?;
            if recovered > 0 {
                tracing::info!("recovered {recovered} interrupted jobs");
            }
            let ai = Ai::new(&data_dir);
            tauri::async_runtime::spawn(ai.idle_reaper());
            let state = AppState::new(storage, ai, data_dir);
            state.storage.name_first_profile(i18n::first_profile_name(state.lang()))?;
            theme::apply(app.handle(), theme::stored(&state.storage));
            app.manage(state);
            let items = tray::build_tray(app.handle())?;
            *lock(&app.state::<AppState>().tray) = Some(items);

            for sc in [sc_stack, sc_add, sc_shot, sc_rec] {
                if let Err(e) = app.global_shortcut().register(sc) {
                    tracing::warn!("shortcut {sc:?} not registered: {e}");
                }
            }
            worker::spawn_worker(app.handle().clone());
            reminders::spawn(app.handle());
            agents::watch(app.handle());
            cleanup::spawn(app.handle());
            tray::refresh_tray(app.handle());
            tray::refresh_profiles(app.handle());
            windows::show_stack(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if window.label() == "comment" {
                    capture::finish_comment(window.app_handle(), None);
                }
                let _ = window.hide();
            }
            WindowEvent::Focused(false) if window.label() == "quickadd" => {
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_items,
            commands::quick_add,
            commands::set_field,
            commands::delete_item,
            commands::set_reminder,
            commands::remove_reminder,
            commands::take_open_item,
            commands::clear_stack,
            commands::comment_target,
            commands::save_comment,
            commands::start_dictation,
            commands::stop_dictation,
            commands::add_tag,
            commands::remove_tag,
            commands::list_tags,
            commands::capture_screenshot,
            commands::toggle_recording,
            commands::save_recording,
            commands::cancel_recording,
            commands::recording_state,
            commands::status,
            commands::set_processing,
            commands::stop_runtimes,
            commands::list_models,
            commands::select_model,
            commands::delete_model,
            commands::hf_files,
            commands::download_model,
            commands::download_default_models,
            commands::cancel_download,
            commands::download_state,
            commands::open_permission_settings,
            commands::reveal_data_dir,
            commands::show_quick_add,
            commands::list_profiles,
            commands::select_profile,
            commands::create_profile,
            commands::rename_profile,
            commands::delete_profile,
            commands::get_language,
            commands::set_language,
            commands::get_theme,
            commands::set_theme,
            commands::agent_access,
            commands::set_agent_access,
            commands::install_in_claude_desktop,
            commands::hide_quick_add,
            commands::restart_app
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            // try_state: setup may have failed before the state was managed.
            if let Some(state) = app.try_state::<AppState>() {
                capture::save_on_exit(&state);
                let ai = Arc::clone(&state.ai);
                tauri::async_runtime::block_on(async move { ai.shutdown().await });
            }
        }
    });
    std::process::ExitCode::SUCCESS
}
