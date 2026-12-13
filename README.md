# Put On Stack

Minimalistic note picker without registrations and subscriptions.

- Create fast notes using text, audio records and screenshots.
- Transcribe audio and screenshots using offline open-weight models.
- MCP for AI agents
- Hot-keys are supported so no need to open the app to put something on the stack.
- Configure notifications or just ask the AI model to do it on your behalf.

## Text note
![Typing a note that asks for a reminder](docs/text.gif)

## Audio note
![Recording a voice note that asks for a reminder](docs/audio.gif)

## Note from screenshot
![Taking a screenshot and commenting on it](docs/screen.gif)

## Installation
Needs a Mac with Apple Silicon and macOS 14.5 or later.

1. Download the DMG from the [latest release](https://github.com/zzzevaka/put-on-stack/releases/latest), open it and drag **Put On Stack** to **Applications**.
2. Open the app. macOS blocks the first start, because the app is not notarized by Apple: go to **System Settings → Privacy & Security**, find the message about Put On Stack and click **Open Anyway**.
3. Click **download the models** in the app: 3.9 GB, once. After that everything works offline. Without the models it is a plain note-taking app; AI can also be turned off in Settings.

macOS asks for access to the microphone, the screen and notifications when you first use them, and asks again after an update.

---
Building from source and internals: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)  
License: [MIT](LICENSE)
