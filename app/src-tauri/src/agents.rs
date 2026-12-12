//! Access for agents: the app's side of the MCP server (`crates/mcp`).

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::tray::notify_changed;

/// Argument that starts the MCP server instead of the app.
pub const MCP_ARG: &str = "mcp";
/// Same as `identifier` in tauri.conf.json; the server runs without Tauri.
const IDENTIFIER: &str = "app.putonstack.dev";
const CHECK_EVERY: Duration = Duration::from_secs(1);

/// Runs the server on stdin and stdout; nothing else may print to stdout.
pub fn serve() -> std::process::ExitCode {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let database = home.join("Library/Application Support").join(IDENTIFIER).join("putonstack.sqlite");
    let result = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt.block_on(putonstack_mcp::run(&database)),
        Err(e) => Err(e.into()),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("put-on-stack: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[derive(Serialize)]
pub struct Access {
    on: bool,
    /// Terminal command that connects Claude Code.
    command: String,
}

pub fn access(state: &AppState) -> Access {
    let exe = std::env::current_exe().unwrap_or_default();
    Access {
        on: putonstack_mcp::enabled(&state.storage),
        command: format!("claude mcp add --scope user put-on-stack -- \"{}\" {MCP_ARG}", exe.display()),
    }
}

/// Shows what agents change: they write to the database from another process.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut seen = state.storage.version().ok();
        loop {
            tokio::time::sleep(CHECK_EVERY).await;
            if !putonstack_mcp::enabled(&state.storage) {
                continue;
            }
            let now = state.storage.version().ok();
            if now != seen {
                seen = now;
                notify_changed(&app, None);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn identifier_is_the_one_of_the_app() {
        assert!(include_str!("../tauri.conf.json").contains(&format!("\"identifier\": \"{}\"", super::IDENTIFIER)));
    }
}
