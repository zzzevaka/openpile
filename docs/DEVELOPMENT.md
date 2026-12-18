# Development

One app for the Mac (macOS 26, Apple Silicon) and the iPhone (iOS 26), in Swift and SwiftUI. Everything runs on the device.

The app was called Put On Stack. The identifiers (`app.putonstack.…`), the container in iCloud and the folder of the notes keep that
name: with others, the notes and the permissions on the devices and the sync would be lost.

## Layout
`app/` is the Xcode project:
- `Core/` — no user interface: the notes in SQLite with full-text search (`Storage`, the only code that knows SQL; what other devices get is in `Replica`), reminders, reminders
  in words (`Spoken`), what Apple's model is asked and how its answers are checked (`Prompts`)
- `App/` — both platforms: the notes on screen and what changes them (`Stack`), making the cards (`Processor`), a note that is being
  written (`Draft`), the open note, attachments, recording, speech, notifications
- `Mac/` — windows, menu bar, hotkeys, screenshots, settings, pausing music during a recording, the command line
- `iPhone/`, `ShareExtension/`, `Widgets/` — navigation, share sheet, Siri and shortcuts, widget
- `Shared/` — also for the extensions: the folder that the share sheet fills, and the translations (`Localizable.xcstrings`)
- `Engines/` — whisper.cpp behind three functions, built to a framework by `scripts/whisper.sh`
- `Tests/` for both, `MacTests/`, `iPhoneTests/`; `Evals/` tries the prompts with the real model

The only dependency is whisper.cpp. SQLite is the system's.

Do not import PhotosUI on the iPhone: linked, it took more than a second of every start in the simulator. `PhotoPicker` loads it when needed.

## A note
A note has a title, a text, tags, perhaps a reminder, comments (by the user or by an agent through the command line; added and deleted,
never changed, so that two devices can merge them), and attachments: pictures and recordings, each with the text read or heard
in it. Its text is the user's own, typed or said, until the model writes another one; then the user's words are shown as an
attachment of the kind `original`, which is worked out and not stored. An edit by the user always wins.

It is on the stack, in a folder of the user's or in the archive, which does not remind. A new note goes where the user is looking.
Notes are in the order of their time until the user drags one: it gets a position between its neighbours (`Storage.rank`), the others stay as they are.

Cards (title, text, tags) and reminders come from Apple's model (Foundation Models). Notes in a language that it does not know are
kept as they are.

Voice: whisper.cpp with large-v3-turbo, 574 MB that are part of the app. It works while the recording goes on
(`LiveTranscript`): a phrase is done at a pause in the speech and comes into the text, what follows is shown as it is heard so far, from
a quicker pass over half of Whisper's 30 seconds. Text in pictures: Vision.

## Lock
A folder can be locked (in the menu of folders, on all devices of the user): `Lock` shows it and its notes only after Face ID, Touch ID or
the password, and opens all locked folders at once until the iPhone app goes to the background, or the Mac's window is closed or the Mac
is locked or sleeps. The stack, other folders and new notes never need it. Locking a folder or ending that asks too; a locked folder that
is not open cannot be renamed or deleted. The command `openpile` never shows locked folders, their notes or the tags only they have,
nor notes of a folder that has not come from another device yet (`Storage`, `hidingLocked`). It
hides and does not encrypt: the SQLite file is as open as before.

## Sync
The notes of the devices with the same Apple Account are kept equal through the user's own iCloud: `Sync` carries the changes with
`CKSyncEngine`, `Replica` knows what has changed and which version wins. The SQLite file stays what the app works with.

- Triggers note every change in `sync_pending`, also those by the command line. `sync_base` has each record as iCloud had it last, so
  it is known which side has changed what: changes of different parts are both kept, of the same part the later one, and a deletion wins
- Notes, folders and attachments are records of one type with one encrypted field, a JSON object of texts; attachments also have a file.
  A new key needs no change of the schema in iCloud, and older versions of the app keep it
- The device where a note was made also makes its card
- Off unless `app/Config/Local.xcconfig` has `ICLOUD = -iCloud` and `ICLOUD_CONTAINER = <container>`, which need a paid account

## App Store
Both apps have the bundle id `app.putonstack.ios`, to be one app there. `zsh scripts/store.sh` builds them, `zsh scripts/store.sh upload`
sends them to App Store Connect; the texts are in [APP_STORE.md](APP_STORE.md). There the Mac app runs in a sandbox (`STORE`): it has a
folder for the notes of its own, does not pause music during a recording, and does not install the command `openpile`.

A build from Xcode syncs with the Development environment of iCloud, one from TestFlight or the App Store with Production. They do not
see each other's notes. A device that changes from one to the other sends everything again (`Storage.use(server:)`).

## Build
Needs Xcode 27 and cmake (`brew install cmake`).

```bash
zsh scripts/whisper.sh        # whisper.cpp, once
zsh scripts/speech-model.sh   # its model, once
open app/OpenPile.xcodeproj
```
The schemes are `OpenPileMac` and `OpenPile` (iPhone). Put `DEVELOPMENT_TEAM = <team id>` into `app/Config/Local.xcconfig`
(not in the repository): an iPhone needs it, and macOS then keeps the granted permissions between builds. With a free account the
app on the iPhone stops opening after 7 days and has to be installed again.

`zsh scripts/build.sh` builds the Mac app to `target/mac`, `zsh scripts/release.sh` also the DMG. It is not notarized, so macOS
blocks the first start until System Settings > Privacy & Security > Open Anyway.

## The Mac app
- In the menu bar, not in the Dock. The notes are in `~/Library/Application Support/Put On Stack`
- One window for a new note (`ComposeView`). The hotkeys open it empty, with a recording that runs, or with a screenshot; what comes
  while it is open is added to the note in it. Return saves, Option-Return is a new line, Esc throws the note away
- Screenshots: `screencapture -i`, the system's own tool. Without the permission for screen recording it would show only the wallpaper
- What is playing is paused before the microphone opens and goes on afterwards (`Playback.swift`, through the private MediaRemote
  framework), because Bluetooth headphones change their volume when their microphone opens
- A change of the language restarts the app, since the system reads it only at the start

## The iPhone app
- Ways in: the share sheet, and the window for a new note from the app, its widget or the shortcut New Note, also for the Action button
- Siri: "Remind me to call Mark tomorrow" through Apple's schema for reminders (`SiriReminders.swift`, iOS 27). Siri decides which app
  gets it; with the app's name ("… in OpenPile") there is no doubt. "Save to OpenPile" asks for a text

## Command line
Started with a command, the Mac app does not open but answers in JSON: `list` (by place, tag, text), `show`, `tags`, `tag`, `untag`,
`comment`, `uncomment`; `openpile help` explains them. It shares only the database with the app, works while the app is closed, and cannot
edit or delete notes. A note can be a task for an agent: it comments with its name, the user answers under the note. README.md says how to put it on the path.

The Mac app is also the command `openpile`, see `openpile --help`. When it starts from Applications, it puts a link into
`/usr/local/bin`, or else into Homebrew's `/opt/homebrew/bin`, whichever it may write to (`ShellCommand`). Where neither is possible
without an administrator's password, Settings has a button for it. A link or program of the same name that is not ours is left alone.

## Tests
```bash
xcodebuild test -project app/OpenPile.xcodeproj -scheme OpenPileMac -destination 'platform=macOS'
xcodebuild test -project app/OpenPile.xcodeproj -scheme OpenPile -destination 'platform=iOS Simulator,name=iPhone 17'
```
`zsh scripts/evals.sh` prints the cards and reminders that Apple's model makes of sample notes on this Mac;
`zsh scripts/evals.sh reminders` counts how many of `app/Evals/reminders.tsv` it gets right. In the iOS 27 simulator on
macOS 26 the model does not answer.

Not covered, check by hand: screenshots, the microphone, the permission prompts, hotkeys, Siri.

## GitHub Actions
- `test.yml`: all tests, on every push to `main` and every pull request
- `release.yml`: builds the DMG and attaches it to the release. To release, publish a GitHub release with a tag like `v0.2.0`.
  "Run workflow" builds the DMG without a release and keeps it as an artifact. Signed ad-hoc: after an update macOS asks for the
  permissions again

## Known limits
- Sync needs a build that is signed with a paid developer account, so the DMG is without it
- A list shows 500 notes; older ones are found by search
- No automatic updates; the DMG is not notarized
