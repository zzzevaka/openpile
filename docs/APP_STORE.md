# App Store

What goes into App Store Connect. One app for both platforms, bundle id `app.putonstack.ios`.

## Texts (English)
**Subtitle**
```
Voice, photo and text notes
```
**Promotional text**
```
Type it, say it or snap it. OpenPile writes down your voice, reads your pictures and reminds you when you ask, all on your device.
```
**Keywords**
```
voice,memo,transcribe,dictation,reminder,inbox,todo,screenshot,capture,stack,tags,offline,private
```
**Description**
```
OpenPile is one pile for everything you want to remember. Put a note on it in a second and deal with it later.

FAST
• Type, speak, take a photo or choose a picture
• On the Mac, hotkeys open a new note from any app, record your voice or take a screenshot of a part of the screen
• On the iPhone, use the share sheet, the widget or Siri

VOICE BECOMES TEXT
• Your words appear while you speak
• The recording stays with the note
• The speech recognition is part of the app and works without the internet

IT SORTS ITSELF
• Apple Intelligence gives your notes titles and suggests tags
• Say or write "remind me tomorrow at 10 to call Mark", and the reminder is set
• Text in pictures is read, so you can search for it

YOURS
• Folders, tags and an archive, in the order you want
• Your devices stay in sync through your own iCloud
• Lock your notes with Face ID or Touch ID if you want
• No account, no ads, no tracking. The app is open source

Titles, suggested tags and reminders in your own words need a device with Apple Intelligence turned on, and work in the languages it supports. Everything else works without it.
```
**Support URL** `https://github.com/zzzevaka/openpile/issues`
**Marketing URL** `https://github.com/zzzevaka/openpile`
**Privacy policy URL** `https://github.com/zzzevaka/openpile/blob/main/docs/PRIVACY.md`

## Answers
- Category: Productivity, second: Utilities
- App Privacy: data is not collected. Notes in the user's own private iCloud database cannot be read by the developer
- Age rating: "No" and "None" everywhere
- Content rights: no third-party content
- Encryption: answered in the build (`ITSAppUsesNonExemptEncryption`)

## Notes for the review
```
No account is needed. The app has no server; notes sync through the user's private iCloud database.

Mac: OpenPile lives in the menu bar. Control-Option-T opens a new note, Control-Option-R records a voice note, Control-Option-S takes a screenshot of a part of the screen that the user selects (needs the Screen Recording permission), Control-Option-Space shows the notes. The hotkeys can be changed in Settings.

iPhone: tap the pencil to write a note. The microphone turns speech into text on the device.

Titles, suggested tags and reminders in the user's own words are made by Apple's on-device Foundation Models and need Apple Intelligence. Without it the notes are kept as they are.
```

## A new version
1. `MARKETING_VERSION` in `app/Config/Project.xcconfig`
2. If `app/Core/Replica.swift` or `app/App/Sync.swift` has a new record type or field: deploy the schema to Production in the CloudKit Console. A new key inside `content` needs nothing
3. Publish a release on GitHub with the tag `v<version>`: the TestFlight workflow builds both apps and sends them. Or by hand: `zsh scripts/store.sh upload`

## TestFlight from GitHub
`.github/workflows/testflight.yml` runs for every published release, with the version of its tag, and from the Actions tab
(Run workflow) with the version of `Project.xcconfig`. The build number is the time, as with `store.sh`. Its secrets, in
Settings > Secrets and variables > Actions:

| Secret | What |
|---|---|
| `APPLE_TEAM_ID` | The team id, as in `Local.xcconfig` |
| `ASC_KEY_ID` | The key id of an App Store Connect API key with the role Admin (Users and Access > Integrations > Team Keys) |
| `ASC_ISSUER_ID` | The issuer id above that list of keys |
| `ASC_KEY_P8` | The whole text of the key's `AuthKey_<id>.p8`, which can be downloaded only once |
| `APPLE_DEVELOPMENT_P12` | An Apple Development certificate with its private key, exported from Keychain Access as .p12, in base64: `base64 -i cert.p12 \| pbcopy` |
| `APPLE_DEVELOPMENT_P12_PASSWORD` | The password given to that export |

The archives are signed with the development certificate and the profiles that Xcode makes with the key; the export signs them again
with Apple's cloud managed distribution certificates, which is why the key needs Admin.
