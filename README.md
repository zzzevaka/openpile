# Put On Stack — PoC

Menu-bar app for macOS 26 (Apple Silicon): capture text / screenshot / voice, process locally
(llama-server + whisper-server on Metal), triage in one Stack.

## Layout
- `crates/core` — domain types, tag normalization, field priority (user > AI > placeholder)
- `crates/storage` — SQLite (WAL) + FTS5 trigram, the only DB owner
- `crates/ai` — supervisor for llama-server / whisper-server, prompts, JSON-schema output
- `crates/macos` — screen capture permission + `screencapture -i`, mic recording (cpal → 16 kHz WAV)
- Reminders: rules in `crates/core/src/reminder.rs`, scheduling in `app/src-tauri/src/reminders.rs`; macOS delivers them (`UNUserNotificationCenter`), also while the app is closed
- `app/` — Tauri 2 + React UI (Stack, Quick Add), tray menu, global shortcuts

## Prerequisites
`brew install llama.cpp whisper-cpp`, rustup, Node. Models: download and switch them
in Settings (Hugging Face repositories), or put files in
`~/Library/Application Support/app.putonstack.dev/models`. The defaults:
Qwen3VL-8B-Instruct-Q4_K_M.gguf + mmproj-Qwen3VL-8B-Instruct-F16.gguf (Qwen/Qwen3-VL-8B-Instruct-GGUF),
ggml-large-v3-turbo-q5_0.bin (ggerganov/whisper.cpp).

## Build & run
```bash
cd app && npm install
PATH="/usr/bin:$PATH" npx tauri build --debug --bundles app   # /usr/bin first: a pip `xattr` breaks bundling
open "../target/debug/bundle/macos/Put On Stack.app"
```
DMG for other Macs: `zsh scripts/release.sh`. It is not notarized, so macOS blocks the first start
until System Settings > Privacy & Security > Open Anyway.

Signed with the Apple Development identity in `tauri.conf.json`, so permissions survive rebuilds.

## Profiles
Each profile has its own items, tags and files (`profiles/<id>/attachments`); models and app settings
are shared. All profiles live in one database: rows carry `profile_id`, UUIDs, `updated_at`, `revision`
and `deleted_at`, ready for a later sync. The active profile is a setting of this Mac.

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

## PoC deviations from the design doc
- llama/whisper binaries are copied from Homebrew at build time (`scripts/bundle-runtime.sh`), not built from pinned sources.
- rusqlite instead of sqlx; captures/attachments folded into `items` (capture columns are immutable).
- Split GGUFs and gated Hugging Face repositories are not supported; no clipboard paste / drag & drop; no Settings window (a settings view in Stack).
