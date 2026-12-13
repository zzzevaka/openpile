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

const NAME: &str = "put-on-stack";

#[derive(Serialize)]
pub struct Access {
    on: bool,
    /// Started from the DMG or the Downloads folder: macOS then runs it from a path that
    /// changes, so nothing can be connected to it.
    misplaced: bool,
    clients: Vec<Client>,
}

/// How to connect one agent app: a Terminal command, or a part of its config file.
#[derive(Serialize)]
pub struct Client {
    id: &'static str,
    name: &'static str,
    /// "command", "config" or "install" (a button instead of text).
    kind: &'static str,
    text: String,
    /// The config file to add `text` to.
    file: Option<&'static str>,
}

pub fn access(state: &AppState) -> Access {
    let exe = exe();
    Access { on: putonstack_mcp::enabled(&state.storage), misplaced: is_temporary(&exe), clients: clients(&exe) }
}

fn is_temporary(exe: &str) -> bool {
    exe.contains("/AppTranslocation/") || exe.starts_with("/Volumes/")
}

fn exe() -> String {
    std::env::current_exe().unwrap_or_default().display().to_string()
}

fn clients(exe: &str) -> Vec<Client> {
    let json = |v: serde_json::Value| serde_json::to_string_pretty(&v).unwrap_or_default();
    let client = |id, name, kind, text: String, file| Client { id, name, kind, text, file };
    vec![
        client("claude-desktop", "Claude Desktop", "install", String::new(), None),
        client("claude-code", "Claude Code", "command", format!("claude mcp add --scope user {NAME} -- \"{exe}\" {MCP_ARG}"), None),
        client("codex", "Codex", "command", format!("codex mcp add {NAME} -- \"{exe}\" {MCP_ARG}"), None),
        client(
            "opencode",
            "opencode",
            "config",
            json(serde_json::json!({"mcp": {"servers": {NAME: {"type": "local", "command": [exe, MCP_ARG]}}}})),
            Some("~/.config/opencode/opencode.json"),
        ),
        client(
            "other",
            "Cursor, Windsurf…",
            "config",
            json(serde_json::json!({"mcpServers": {NAME: {"command": exe, "args": [MCP_ARG]}}})),
            None,
        ),
    ]
}

/// Builds a Claude Desktop extension that starts this app's server and opens it:
/// Claude Desktop shows its own install dialog.
pub fn install_in_claude_desktop(data_dir: &std::path::Path) -> std::io::Result<()> {
    let bundle = bundle(data_dir)?;
    let opened = std::process::Command::new("/usr/bin/open").arg("-b").arg("com.anthropic.claudefordesktop").arg(&bundle).status()?;
    if !opened.success() {
        return Err(std::io::Error::other("claude_desktop_missing"));
    }
    Ok(())
}

/// Writes `Put On Stack.mcpb` to the staging folder.
fn bundle(data_dir: &std::path::Path) -> std::io::Result<PathBuf> {
    let dir = data_dir.join("staging").join("mcpb");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec_pretty(&manifest())?)?;
    std::fs::write(dir.join("icon.png"), include_bytes!("../icons/128x128.png"))?;
    // Claude Desktop wants the program inside the extension: a launcher of the app's own.
    let launcher = dir.join(LAUNCHER);
    std::fs::create_dir_all(launcher.parent().unwrap_or(&dir))?;
    std::fs::write(&launcher, format!("#!/bin/sh\nexec '{}' {MCP_ARG}\n", exe().replace('\'', r"'\''")))?;
    std::fs::set_permissions(&launcher, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    let bundle = data_dir.join("staging").join("Put On Stack.mcpb");
    let _ = std::fs::remove_file(&bundle);
    let zipped = std::process::Command::new("/usr/bin/zip").arg("-qr").arg(&bundle).arg(".").current_dir(&dir).status()?;
    if !zipped.success() {
        return Err(std::io::Error::other("zip failed"));
    }
    Ok(bundle)
}

const LAUNCHER: &str = "server/put-on-stack";

/// MCPB manifest (github.com/modelcontextprotocol/mcpb). The server is the app itself;
/// the extension holds only a launcher for it.
fn manifest() -> serde_json::Value {
    let tool = |name: &str, description: &str| serde_json::json!({"name": name, "description": description});
    serde_json::json!({
        "manifest_version": "0.3",
        "name": NAME,
        "display_name": "Put On Stack",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Read your notes from Put On Stack, search them by tag or text, and change their tags.",
        "author": {"name": "Put On Stack"},
        "icon": "icon.png",
        "server": {
            "type": "binary",
            "entry_point": LAUNCHER,
            "mcp_config": {"command": format!("${{__dirname}}/{LAUNCHER}"), "args": []}
        },
        "tools": [
            tool("list_notes", "List notes, by tag or text"),
            tool("get_note", "Read a whole note"),
            tool("list_tags", "List the tags in use"),
            tool("add_tag", "Add a tag to a note"),
            tool("remove_tag", "Remove a tag from a note")
        ],
        "compatibility": {"platforms": ["darwin"]}
    })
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
    use super::*;

    /// Leaves the bundle in the system temp folder for a look: `-- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn writes_the_claude_desktop_bundle() {
        let dir = std::env::temp_dir().join("put-on-stack-mcpb-test");
        let _ = std::fs::remove_dir_all(&dir);
        println!("{}", bundle(&dir).unwrap().display());
    }

    #[test]
    fn configs_name_the_app_and_parse() {
        let exe = "/Applications/Put On Stack.app/Contents/MacOS/putonstack";
        for c in clients(exe) {
            match c.kind {
                "config" => assert!(serde_json::from_str::<serde_json::Value>(&c.text).unwrap().to_string().contains(exe)),
                "command" => assert!(c.text.ends_with(&format!("\"{exe}\" mcp")), "{}", c.text),
                _ => {}
            }
        }
        assert!(!is_temporary(exe));
        assert!(is_temporary("/Volumes/Put On Stack/Put On Stack.app/Contents/MacOS/putonstack"));
        assert!(is_temporary("/private/var/folders/x/T/AppTranslocation/1/d/Put On Stack.app/Contents/MacOS/putonstack"));
        assert_eq!(manifest()["server"]["mcp_config"]["command"], "${__dirname}/server/put-on-stack");
    }

    #[test]
    fn identifier_is_the_one_of_the_app() {
        assert!(include_str!("../tauri.conf.json").contains(&format!("\"identifier\": \"{}\"", super::IDENTIFIER)));
    }
}
