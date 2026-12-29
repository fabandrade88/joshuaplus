# Joshua+ on phones

The phone app is the same Tauri app as the desktop one, with its own screens (`app/src/lib/components/phone/`) and a small amount of phone-only code in `app/src-tauri/src/phone.rs`. iPhone comes first, Android later.

Status: the prototype (import, separate, play) runs on a computer. It has not been built for or run on a phone yet, so everything under "Building" below is untested.

## Trying it without a phone

```sh
cd app
pnpm phone        # the real app in a phone-sized window, with its own library
pnpm preview:ui   # only the interface: http://127.0.0.1:1421/?phone=1 (&engine=0: before the download)
```

`pnpm phone` uses the identifier `app.joshuaplus.mobile`, which is also what turns the phone behaviour on (`phone::is_phone`). Its library never mixes with the desktop app's.

## What is different on a phone

- **Separation** loads the network with `Footprint::Small`. ONNX Runtime's constant folding would otherwise peak at 4.7 GB. Measured on an M4 Pro with a 4:10 song: 1.49 GB, 60 s. Check with `cargo run --release -p joshua-ai --example bench -- <model-dir> <audio> <out-dir> auto small`. The session is freed once the queue is empty.
- **The engine is never downloaded without asking** (App Review Guideline 4.2.3). Imports fail with `model_missing`, and songs in the inbox wait.
- **The library** is the app's documents folder, looked up on every start because iOS moves it. Half-finished imports are cleared at start: phones close apps without warning.
- **Picked songs** arrive as `file://` (iPhone, already a temporary copy) or `content://` (Android, copied by `import::copy_stream`) addresses. Temporary copies are removed after the import; a file the user owns never is.
- **Sound** starts with the first song, not with the app, so opening Joshua+ does not stop other music.
- **Left out for now:** MIDI, audio inputs, recording, video, lyrics, cloud separation, update check.

## Building for iPhone

Needs Xcode 26 or later with the iOS platform, and the phone in Developer Mode.

1. `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`
2. `cd app && pnpm tauri ios init`. This creates `src-tauri/gen/apple`, which is committed.
3. In `src-tauri/gen/apple/project.yml`, add `- path: ../../ios` to the target's `sources` and run `xcodegen generate` there. That adds `JoshuaPhone.m` (sound with the Silent switch on, iCloud Backup exclusions) and `PrivacyInfo.xcprivacy`.
4. `APPLE_DEVELOPMENT_TEAM=<team id> pnpm tauri ios dev --release`. Do not commit the team id.

Write down the time and memory shown under "Last separation", whether the phone gets hot, and whether the system closes the app.

## Building for Android

Needs Android Studio (SDK and NDK). `pnpm tauri android init`, then `pnpm tauri android dev`.

## App Store checklist

From Apple's documentation as read on 2026-12-30; read it again before submitting.

| Source | Requirement | State |
|---|---|---|
| Guideline 4.2.3 | Disclose the size and ask before downloading what the app needs | Done |
| Guideline 5.1.1 | Privacy policy in App Store Connect and in the app | Screen done; `PRIVACY.md` must be on `main` |
| Guideline 5.1.2 | Permission before sharing data with third parties, AI included | Nothing is shared |
| Guideline 2.5.4 | Background modes only for their purpose | None used. Long separations: `BGContinuedProcessingTask` (iOS 26), never a silent audio stream |
| Guideline 2.5.14 | Consent and a visible sign while recording | With recording |
| Guideline 5.1.1 (ii) | Purpose strings match what the app does | `Info.plist` (shared with macOS) already asks for microphone and camera, which the phone app does not use yet |
| Guideline 3.1.1 | No license keys to unlock features | Cloud separation (own key) is not in the phone app |
| Guidelines 5.2.2, 5.2.3 | Authorisation for third-party services; no media downloads | Lyrics are not in the phone app; only the user's own files |
| Guideline 2.3.10 | No mention of other mobile platforms | Keep phone texts neutral |
| Guideline 2.1 | Complete and tested on a device | Remove the "beta" mark from the phone app before submitting |
| Privacy manifest | Collected data and required reason API | `ios/PrivacyInfo.xcprivacy`; compare with Xcode's privacy report |
| Third-party SDKs | Manifest for listed SDKs | ONNX Runtime links Abseil and Protobuf, both listed: check at the first upload |
| iCloud Backup | Exclude what can be made again | `ios/JoshuaPhone.m`; check on a device |
| Export compliance | Encryption questions | TLS comes from rustls, not from iOS: answer accordingly |
| Upcoming requirements | Xcode 26 and the iOS 26 SDK or later | Needs Xcode |
| App icon | 1024 × 1024, no transparency | The current source is 512 px with transparency |
