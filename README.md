# OpenPile: Quick Notes

Minimalistic note picker for the Mac and the iPhone without registrations and subscriptions.

![The stack of notes on the Mac and on the iPhone](docs/images/openpile.png)

- Create fast notes using text, voice and pictures; on the Mac also from a part of the screen.
- Voice becomes text with Whisper, pictures are read, and Apple Intelligence adds titles, tags and reminders. Everything happens on the device.
- Ask for a reminder in your own words: "remind me tomorrow at 10 to call Mark".
- Hotkeys on the Mac, the share sheet, a widget and Siri on the iPhone: no need to open the app to put something on the stack.
- Drag notes into the order you want, sort them into folders of your own, archive what is done.
- A command line for AI agents and scripts.

## Installation on the Mac
Needs a Mac with Apple Silicon and macOS 26 or later. Titles, tags and reminders need Apple Intelligence and work in the languages it knows; other notes are kept as they are.

1. Download the DMG from the [latest release](https://github.com/zzzevaka/openpile/releases/latest), open it and drag **OpenPile** to **Applications**.
2. Open the app. macOS blocks the first start, because the app is not notarized by Apple: go to **System Settings → Privacy & Security**, find the message about OpenPile and click **Open Anyway**.

macOS asks for access to the microphone, the screen and notifications when you first use them, and asks again after an update.

| Hotkey | |
|---|---|
| ⌃⌥T | new note |
| ⌃⌥R | new note with your voice; again to finish |
| ⌃⌥S | screenshot of a part of the screen |
| ⌃⌥Space | show the stack |

They can be changed in Settings.

## iPhone
![A reminder in your own words, a voice note and a photo on the iPhone](docs/images/iphone.png)

The app has to be built with Xcode, see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). Needs iOS 26.

## Agents and scripts
The app is also a command-line tool that lists notes, shows one and changes tags:

```bash
ln -s "/Applications/OpenPile.app/Contents/MacOS/openpile" /usr/local/bin/openpile
openpile help
```

Tell your agent about it, for example in `CLAUDE.md`: "My notes are in OpenPile, see `openpile help`."

---
Building from source and internals: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)  
License: [MIT](LICENSE)
