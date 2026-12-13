# Development

Menu-bar app for macOS 14.5 and later (Apple Silicon): capture text, screenshots and voice, process locally
(llama-server + whisper-server on Metal), triage in one Stack.

## Layout
- `crates/core` — domain types, tag normalization, field priority (user > AI > placeholder)
- `crates/storage` — SQLite (WAL) + FTS5 trigram, the only DB owner
- `crates/ai` — supervisor for llama-server / whisper-server, prompts, JSON-schema output
- `crates/prompts` — what the models are asked and how their answers are checked, shared by both apps
- `crates/mobile` — the core of the iPhone app behind one C function, see below
- `crates/mcp` — MCP server for agents (stdio); the app starts as one with the argument `mcp`
- `crates/macos` — screen capture permission + `screencapture -i`, mic recording (cpal → 16 kHz WAV)
- Recording uses the default input. What is playing is paused first and goes on afterwards (`crates/macos/src/playback.rs`,
  through the private MediaRemote framework), because Bluetooth headphones change their volume when their microphone opens
- Reminders: rules in `crates/core/src/reminder.rs`, scheduling in `mac/src-tauri/src/reminders.rs`; macOS delivers them (`UNUserNotificationCenter`), also while the app is closed
- `mac/` — the Mac app: Tauri 2 + React UI (Stack, Quick Add), tray menu, global shortcuts

## A note and its attachments
A note has a title, a text, tags, perhaps a reminder, and attachments: pictures and recordings (table `attachments`, with the
text read or heard in each). Its text is the user's own, typed or said, until the model writes another one; then the user's
words are shown as an attachment of the kind `original`, which is worked out from `items.content_text` and the recordings, and not stored.
An edit by the user always wins. An archived note (`items.archived_at`) is out of the stack, its search and its clearing, and does not remind. Databases from before are converted at the first start, after a copy (`putonstack.bak-…`).

## Prerequisites
Xcode, cmake (`brew install cmake`), rustup, Node. The first build also compiles the model servers (a minute or two). Models: download and switch them
in Settings (Hugging Face repositories), or put files in
`~/Library/Application Support/app.putonstack.dev/models`. The defaults:
Qwen3VL-4B-Instruct-Q4_K_M.gguf + mmproj-Qwen3VL-4B-Instruct-F16.gguf (Qwen/Qwen3-VL-4B-Instruct-GGUF),
ggml-large-v3-turbo-q5_0.bin (ggerganov/whisper.cpp).

## Build & run
```bash
cd mac && npm install
zsh ../scripts/build.sh
open "../target/debug/bundle/macos/Put On Stack.app"
```
DMG for other Macs: `zsh scripts/release.sh`. It is not notarized, so macOS blocks the first start
until System Settings > Privacy & Security > Open Anyway.

Signed with the Apple Development certificate from the keychain, so permissions survive rebuilds
(another one: `APPLE_SIGNING_IDENTITY`). Without a certificate the signature is ad-hoc.

## iPhone app (prototype)
`ios/` is a SwiftUI app for iOS 26 and later on iPhones with Apple Intelligence. Everything runs on the phone:
- storage, search, reminders, prompts: the Rust crates `core`, `storage` and `prompts`, through `crates/mobile` (JSON in and out)
- cards and reminders: Apple's model (Foundation Models). Notes in a language that it does not know are kept as they are
- text in pictures: Vision. Voice: whisper.cpp with large-v3-turbo, 574 MB that are part of the app
- ways in: the share sheet, and the window for a new note (text, dictation, pictures) from the app, its widget or the shortcut
  New Note, also for the Action button
- Siri: "Remind me to call Mark tomorrow" through Apple's schema for reminders (`ios/App/SiriReminders.swift`, iOS 27). Siri
  decides which app gets it; with the app's name ("… in Put On Stack") there is no doubt. "Save to Put On Stack" asks for a text

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
zsh scripts/ios-engines.sh        # whisper.cpp, once
zsh scripts/ios-speech-model.sh   # its model, once
open ios/PutOnStack.xcodeproj
```
For a phone, put `DEVELOPMENT_TEAM = <team id>` into `ios/Config/Local.xcconfig` (not in the repository). With a free
account the app stops opening after 7 days and has to be installed again.

`zsh scripts/ios-evals.sh` prints the cards and reminders that Apple's model makes of sample notes on this Mac (macOS 26 with
Apple Intelligence); `zsh scripts/ios-evals.sh reminders` counts how many of `crates/prompts/evals/reminders.tsv` it gets right.
The simulator uses the Mac's model: on macOS 26 it does not answer in the iOS 27 simulator.

Not there yet: sync with the Mac, profiles, other interface languages.

## GitHub Actions
- `test.yml`: clippy, Rust and frontend tests, and the iPhone app with its tests, on every push to `main` and every pull request.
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
cd mac && npm test            # Vitest, with mocked Tauri IPC
xcodebuild test -project ios/PutOnStack.xcodeproj -scheme PutOnStack -destination 'platform=iOS Simulator,name=iPhone 17'
```
With the real models: `cargo run -p putonstack-ai --example smoke -- <data dir> <text|image.png|audio.wav>`.

Not covered by automated tests (check by hand): real screen capture and permission prompts,
microphone recording, global shortcuts, tray menu, multi-monitor Quick Add placement.

## Known limits
- Deleting a note moves its file to the Trash; its text stays in the database, marked as deleted, for a later sync.
- The list shows the newest 500 notes; older ones are found by search.
- No automatic updates; the DMG is not notarized.
- Never run on macOS 14 itself: GitHub has no such machines, releases are checked on macOS 15 and 26 (`scripts/check-dmg.sh`).
- rusqlite instead of sqlx; captures/attachments folded into `items` (capture columns are immutable).
- Split GGUFs and gated Hugging Face repositories are not supported; no clipboard paste / drag & drop; no Settings window (a settings view in Stack).
