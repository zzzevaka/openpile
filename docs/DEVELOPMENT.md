# Development

One app for the Mac (macOS 26, Apple Silicon) and the iPhone (iOS 26): SwiftUI, with a core in Rust. Everything runs on the device.

## Layout
- `app/` — the Xcode project
  - `App/` — both platforms: the notes and what changes them (`Stack`), making the cards (`Processor`), a note that is being
    written (`Draft`), the open note, attachments, recording, speech, Apple's model, notifications
  - `Mac/` — windows, menu bar, hotkeys, screenshots, settings, pausing music during a recording
  - `iPhone/`, `ShareExtension/`, `Widgets/` — navigation, share sheet, Siri and shortcuts, widget
  - `Shared/` — also for the extensions: the folder that the share sheet fills, and the translations (`Localizable.xcstrings`)
  - `Engines/` — whisper.cpp behind three functions
- `crates/core` — types and rules: tags, whose text wins, reminders, reminders in words
- `crates/prompts` — what Apple's model is asked and how its answers are checked
- `crates/storage` — SQLite (WAL) and full-text search, the only code that knows SQL
- `crates/mcp` — the MCP server for agents
- `crates/ffi` — the core for Swift: one function with JSON in and out

## A note
A note has a title, a text, tags, perhaps a reminder, and attachments: pictures and recordings, each with the text read or heard
in it. Its text is the user's own, typed or said, until the model writes another one; then the user's words are shown as an
attachment of the kind `original`, which is worked out and not stored. An edit by the user always wins.

It is in one of three places: the stack, the permanent notes or the archive, which does not remind.

Cards (title, text, tags) and reminders come from Apple's model (Foundation Models). Notes in a language that it does not know are
kept as they are. Voice: whisper.cpp with large-v3-turbo, 574 MB that are part of the app. Text in pictures: Vision.

## Build
Needs Xcode 27, cmake (`brew install cmake`) and rustup.

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
zsh scripts/whisper.sh        # whisper.cpp, once
zsh scripts/speech-model.sh   # its model, once
open app/PutOnStack.xcodeproj
```
The schemes are `PutOnStackMac` and `PutOnStack` (iPhone). Put `DEVELOPMENT_TEAM = <team id>` into `app/Config/Local.xcconfig`
(not in the repository): an iPhone needs it, and macOS then keeps the granted permissions between builds. With a free account the
app on the iPhone stops opening after 7 days and has to be installed again.

`zsh scripts/build.sh` builds the Mac app to `target/mac`, `zsh scripts/release.sh` also the DMG. It is not notarized, so macOS
blocks the first start until System Settings > Privacy & Security > Open Anyway.

## The Mac app
- In the menu bar, not in the Dock. The notes are in `~/Library/Application Support/Put On Stack`
- One window for a new note (`ComposeView`). The hotkeys open it empty, with what was said, or with a screenshot; what comes
  while it is open is added to the note in it. Return saves, Option-Return is a new line, Esc throws the note away
- Screenshots: `screencapture -i`, the system's own tool. Without the permission for screen recording it would show only the wallpaper
- What is playing is paused before the microphone opens and goes on afterwards (`Playback.swift`, through the private MediaRemote
  framework), because Bluetooth headphones change their volume when their microphone opens
- A change of the language restarts the app, since the system reads it only at the start

## The iPhone app
- Ways in: the share sheet, and the window for a new note from the app, its widget or the shortcut New Note, also for the Action button
- Siri: "Remind me to call Mark tomorrow" through Apple's schema for reminders (`SiriReminders.swift`, iOS 27). Siri decides which app
  gets it; with the app's name ("… in Put On Stack") there is no doubt. "Save to Put On Stack" asks for a text

## Agents (MCP)
The app starts as an MCP server on stdin and stdout with the argument `mcp`. It shares only the database with the app: no port,
works while the app is closed, and cannot edit or delete notes. Tools: `list_notes` (by place, tag, text), `get_note`, `list_tags`,
`add_tag`, `remove_tag`.

Claude Code and Codex:
```bash
claude mcp add --scope user put-on-stack -- "/Applications/Put On Stack.app/Contents/MacOS/putonstack" mcp
codex mcp add put-on-stack -- "/Applications/Put On Stack.app/Contents/MacOS/putonstack" mcp
```
Claude Desktop (Settings > Developer > Edit Config), Cursor and others:
```json
{ "mcpServers": { "put-on-stack": { "command": "/Applications/Put On Stack.app/Contents/MacOS/putonstack", "args": ["mcp"] } } }
```

## Tests
```bash
cargo test --workspace
cargo clippy --workspace --all-targets
xcodebuild test -project app/PutOnStack.xcodeproj -scheme PutOnStackMac -destination 'platform=macOS'
xcodebuild test -project app/PutOnStack.xcodeproj -scheme PutOnStack -destination 'platform=iOS Simulator,name=iPhone 17'
```
`zsh scripts/evals.sh` prints the cards and reminders that Apple's model makes of sample notes on this Mac;
`zsh scripts/evals.sh reminders` counts how many of `crates/prompts/evals/reminders.tsv` it gets right. In the iOS 27 simulator on
macOS 26 the model does not answer.

Not covered, check by hand: screenshots, the microphone, the permission prompts, hotkeys, Siri.

## GitHub Actions
- `test.yml`: clippy and all tests, on every push to `main` and every pull request
- `release.yml`: builds the DMG and attaches it to the release. To release, publish a GitHub release with a tag like `v0.2.0`.
  "Run workflow" builds the DMG without a release and keeps it as an artifact. Signed ad-hoc: after an update macOS asks for the
  permissions again

## Known limits
- No sync between the Mac and the iPhone
- A list shows 500 notes; older ones are found by search
- No automatic updates; the DMG is not notarized
