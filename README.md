# Put On Stack

Menu-bar app for macOS 14.5 and later (Apple Silicon): capture text / screenshot / voice, process locally
(llama-server + whisper-server on Metal), triage in one Stack.

## Layout
- `crates/core` — domain types, tag normalization, field priority (user > AI > placeholder)
- `crates/storage` — SQLite (WAL) + FTS5 trigram, the only DB owner
- `crates/ai` — supervisor for llama-server / whisper-server, prompts, JSON-schema output
- `crates/mcp` — MCP server for agents (stdio); the app starts as one with the argument `mcp`
- `crates/macos` — screen capture permission + `screencapture -i`, mic recording (cpal → 16 kHz WAV)
- Recording uses the default input. What is playing is paused first and goes on afterwards (`crates/macos/src/playback.rs`,
  through the private MediaRemote framework), because Bluetooth headphones change their volume when their microphone opens
- Reminders: rules in `crates/core/src/reminder.rs`, scheduling in `app/src-tauri/src/reminders.rs`; macOS delivers them (`UNUserNotificationCenter`), also while the app is closed
- `app/` — Tauri 2 + React UI (Stack, Quick Add), tray menu, global shortcuts

## Prerequisites
Xcode, cmake (`brew install cmake`), rustup, Node. The first build also compiles the model servers (a minute or two). Models: download and switch them
in Settings (Hugging Face repositories), or put files in
`~/Library/Application Support/app.putonstack.dev/models`. The defaults:
Qwen3VL-8B-Instruct-Q4_K_M.gguf + mmproj-Qwen3VL-8B-Instruct-F16.gguf (Qwen/Qwen3-VL-8B-Instruct-GGUF),
ggml-large-v3-turbo-q5_0.bin (ggerganov/whisper.cpp).

## Build & run
```bash
cd app && npm install
zsh ../scripts/build.sh
open "../target/debug/bundle/macos/Put On Stack.app"
```
DMG for other Macs: `zsh scripts/release.sh`. It is not notarized, so macOS blocks the first start
until System Settings > Privacy & Security > Open Anyway.

Signed with the Apple Development certificate from the keychain, so permissions survive rebuilds
(another one: `APPLE_SIGNING_IDENTITY`). Without a certificate the signature is ad-hoc.

## GitHub Actions
- `test.yml`: clippy, Rust and frontend tests on every push to `main` and every pull request.
- `release.yml`: builds the DMG, runs it on macOS 15 and 26, then attaches it. To release, publish a GitHub release with a tag like `v0.2.0`.
  "Run workflow" builds the DMG without a release and keeps it as an artifact.

These DMGs are signed ad-hoc: after an update macOS asks for the screen recording and microphone permissions again.

## Profiles
Each profile has its own items, tags and files (`profiles/<id>/attachments`); models and app settings
are shared. All profiles live in one database: rows carry `profile_id`, UUIDs, `updated_at`, `revision`
and `deleted_at`, ready for a later sync. The active profile is a setting of this Mac.

## Agents (MCP)
Turn it on in Settings > Agents: a button installs it in Claude Desktop (an MCPB extension), and there are the commands for
Claude Code and Codex and the config for opencode and other apps. Tools: `list_notes` (by tag, text,
profile), `get_note`, `list_tags`, `add_tag`, `remove_tag`. The server shares only the database with the app: no port,
works while the app is closed, and cannot edit or delete notes.

## Tests
```bash
cargo test --workspace        # core, storage, ai (fake model server), macos, app pipeline
cargo clippy --workspace --all-targets
cd app && npm test            # Vitest: formatting, Quick Add, Stack with mocked Tauri IPC
```
With the real models: `cargo run -p putonstack-ai --example smoke -- <data dir> <text|image.png|audio.wav>`.

Not covered by automated tests (check by hand): real screen capture and permission prompts,
microphone recording, global shortcuts, tray menu, multi-monitor Quick Add placement.

## Hotkeys
Ctrl+Option+Space Stack · Ctrl+Option+T note · Ctrl+Option+S screenshot · Ctrl+Option+R voice start/stop

## Known limits
- Deleting a note moves its file to the Trash; its text stays in the database, marked as deleted, for a later sync.
- The list shows the newest 500 notes; older ones are found by search.
- No automatic updates; the DMG is not notarized.
- Never run on macOS 14 itself: GitHub has no such machines, releases are checked on macOS 15 and 26 (`scripts/check-dmg.sh`).
- rusqlite instead of sqlx; captures/attachments folded into `items` (capture columns are immutable).
- Split GGUFs and gated Hugging Face repositories are not supported; no clipboard paste / drag & drop; no Settings window (a settings view in Stack).
