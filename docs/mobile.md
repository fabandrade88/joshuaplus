# Joshua+ on phones

The phone app is the same Tauri app as the desktop one, with its own screens (`app/src/lib/components/phone/`) and a small amount of phone-only code in `app/src-tauri/src/phone.rs`. iPhone comes first, Android later.

Status: the prototype runs on an iPhone 16 Pro Max (iOS 27.3): engine download, import from the file picker and the inbox, separation, and playing. The first version is being written. Nothing has been built for Android.

## Trying it without a phone

```sh
cd app
pnpm phone        # the real app in a phone-sized window, with its own library
pnpm preview:ui   # only the interface: http://127.0.0.1:1421/?phone=1 (&engine=0: before the download)
                  # &state=song&whole=1: a song that is not separated
                  # recordings: see the parameters in preview/phoneTakes.ts
```

`pnpm phone` uses the identifier `app.joshuaplus.mobile`, which is also what turns the phone behaviour on (`phone::is_phone`). Its library never mixes with the desktop app's.

## What is different on a phone

- **A song is separated only when the user asks.** An import copies the file and finds the beat; the song then plays as a single track (`separator` is `"none"` in `project.json`). `stems::separate_song` works in the scratch area and `SeparatedStems::publish` puts the result into the song in one short step. If that song is playing, its sound does not change until the next pause or until the user taps the button.
- **Freeing space** (`stems::free_stems`) deletes the separated instruments and keeps the imported file, the recordings, the beat and the mixer settings (`freedTracks`), which come back with the next separation. It refuses if the imported file is gone, since the instruments could not be made again.
- **Instruments are 16-bit FLAC**, about 24 MB per minute of music for the six of them. The desktop app uses the same by default and can be set to 24-bit WAV (`StemFormat`); a phone has no such setting. Measured with a 4:10 song: 397 MB as WAV, 99 MB as FLAC, and the difference stays 82 dB below the music. Songs separated before this change keep their WAV files until the user converts them (`stems::copy_to_flac`): each copy is read back and compared before the WAV file is deleted. Recordings and exports are always 24-bit WAV.
- **Two queues:** imports and separations run on their own threads, so adding songs does not wait for a separation. The queue is not saved: after the app closes, the songs are still there and can be separated again.
- **Separation** loads the network with `Footprint::Small`. ONNX Runtime's constant folding would otherwise peak at 4.7 GB. Measured with a 4:10 song: 1.49 GB and 60 s on an M4 Pro, 1.67 GB and 128 s on an iPhone 16 Pro Max. Phones with less memory have not been tried. Check with `cargo run --release -p joshua-ai --example bench -- <model-dir> <audio> <out-dir> auto small`. The session is freed once the queue is empty.
- **The engine is never downloaded without asking** (App Review Guideline 4.2.3). The app asks at the first separation; until then a separation fails with `model_missing`. Importing and playing do not need it.
- **The library** is the app's documents folder, looked up on every start because iOS moves it. Half-finished imports are cleared at start: phones close apps without warning.
- **Picked songs** arrive as `file://` (iPhone, already a temporary copy) or `content://` (Android, copied by `import::copy_stream`) addresses. iOS deletes its copy whenever it likes, so `import::take_copy` moves it into the library's scratch area as soon as it is picked: a queued song waits for its turn. Temporary copies are removed after the import; a file the user owns never is.
- **Export**: the song screen writes the mix to a 24-bit WAV in `Exports/`, the same way as the desktop app (`export_mix`), and opens the share sheet (`phone::share_export`). Only finished files inside that folder can be shared. The files stay there until the user deletes them.
- **Folders of the user** (`joshua_core::catalog`, `src-tauri/src/catalog.rs`): the user chooses a folder in the system's picker, and Joshua+ lists its songs without copying them. Opening or separating one copies it into the library; the folder itself is never changed.
  - The list is `.joshua/catalog.json`: names, sizes, dates and the bookmark that opens the folder again. The bookmark never reaches the interface, the log or an error message; the interface names a folder by its id and a song by its path, and only paths that the system listed are accepted. A damaged file counts as an empty catalogue. At most 20 folders and 20,000 songs.
  - A folder is read when it is added and when the user asks for it, not at every start. Titles come from the file names: reading tags would download files that are only in the cloud.
  - A song has one row: in the library once it is there, in its folder before that. Every import notes the file's folder, path, name, size and date with the song's id, so a new title, a moved file, or a folder removed and added again does not matter. A file with a new size is offered as a new version and becomes a second song; the first one stays. A file nobody made a note of is compared byte by byte with library songs of the same size after the copy, before it could be imported twice.
  - `native.rs` reports `folder_denied` (choose the folder again), `folder_offline` and `file_gone`; other codes use the general texts.
  - The interface renders only the rows near the screen (`VirtualRows.svelte`). Try it with `&folders=small|large|denied|offline` in the preview; `large` has 5,000 songs.
- **Sound** starts with the first song, not with the app, so opening Joshua+ does not stop other music.
- **The open song is read from disk while it plays** (`joshua_core::stream`); the desktop app keeps it decoded in memory. One thread decodes *pages*: 85 ms of every track, instruments and recordings, at the output rate. Finished pages go to the audio thread through a wait-free ring and come back through another. The audio thread only publishes where the playhead is and what loops, and the reader keeps the next 4 seconds ready, the start of the loop included.
  - *Together or not at all:* a page has all the tracks, so none can drift or drop out alone. If a page is late, the whole timeline waits in silence. `SharedState::underruns` counts this and the log mentions it; waiting after a seek does not count.
  - *Finding a place:* FLAC and WAV files say where every block belongs. Other formats (a song that is not separated) are indexed in the reader's spare time, so a jump in the first moments after opening one can take longer.
  - *Broken files:* a damaged block is silent. A file that ends early or cannot be read is silent from there on, and the log says so once.
  - *Exports* use the same reader and wait for it. They give the same samples as from memory.
  - Measured on an M4 Pro with six instruments of a 4:10 song, 44.1 kHz FLAC played at 48 kHz: 17 MB of memory (730 MB decoded), under 5 ms to open it, 1–3 % of one core while playing, 6 ms from a seek to the sound (10 ms at worst, also with every core busy), no underruns. The mastered export took 6.4 s. Not measured on a phone yet.
- **Left out for now:** MIDI, a choice of audio inputs, video, lyrics, cloud separation, update check.

## Recording on a phone

The musician plays along and records with the microphone the system is using. The recorder is the desktop's (`recorder.rs`): the same capture, the same alignment to the song's clock, and the same rule that a take is saved as it arrived. A phone take has no room, tone, body or level of its own, and is not balanced. What only the phone does is in `app/src-tauri/src/takes.rs`:

- **Opening the microphone.** The first recording asks for permission (`native::request_microphone`). Every recording changes the audio session (`native::set_recording_session`), starts the output again, because its rate and latency may be others now, and opens the system's input. The microphone is closed when the recording ends. Input and output may run at different rates; under 32 kHz (some Bluetooth headsets) the screen says that the quality is low.
- **What arrives is on disk at once.** The sound and the markers for the alignment go to `.joshua/recordings/<id>/` (`capture.rs`), readable up to the last half second at any moment. The folder is removed only once the take is saved, or when the user deletes it.
- **The phone can end a recording.** A thread looks at it four times a second and saves it when the song ends or is paused, when no sound arrives for 1.5 s (a call), when the headphones or the microphone change, when the disk is full, and after the app was stopped in the background.
- **After a closed app** the next start saves what was recorded and says so. It tries once: if that fails, or closes the app again, the recording stays in the list of unsaved ones, where the user can try again or delete it.
- **Earlier takes are kept** (`joshua_core::takes`), up to 100 for a song; then the user has to delete some. One take plays with the song. `project.json` lists only that one, in the format it always had. The others are in `takes/history.json`, with how far the user moved each one in time. The history is written before the project, and every kept file has a name (`rec-<time>-<start>-<id>.wav`) that no other version writes to and that is enough to find it again if the history is damaged. An older app opens such a song with the take that is heard and leaves the rest alone.
- **Timing.** The alignment uses the latency the system reports. What it does not know (above all Bluetooth) is corrected by hand, up to 300 ms, next to the take; the sound on disk does not change. `record_offset_ms` is where new takes start.
- **Speaker.** Without headphones the microphone also records the song. The screen says so before the first take, and nothing is done to the sound.

To measure on a real phone, since nothing here can: how late a take is with the built-in speaker and microphone, with a wired headset and with Bluetooth (record the metronome from the speaker, or tap along; compare with the click in the take); the rate each headset gives; how long the microphone takes to open; and that a call, the lock screen, unplugging the headphones, and closing the app from the app switcher each leave a take.

## Building for iPhone

Needs Xcode 26 or later with the iOS platform, `xcodegen`, and the phone in Developer Mode. The project in `src-tauri/gen/apple` is committed: do not run `tauri ios init` again unless Tauri asks for it, and then restore the `../../ios` source, the extra frameworks in `project.yml` and the icons.

1. `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`
2. The first time only, let Xcode register the phone in your team: open `gen/apple/joshua-app.xcodeproj`, choose your team and the phone, and press Run. The build stops at "Build Rust Code", which only works through the Tauri command; by then the phone is registered.
3. Build and install, from `app`:

   ```sh
   APPLE_DEVELOPMENT_TEAM=<team id> pnpm tauri ios build --export-method debugging \
     --config '{"identifier":"app.joshuaplus.mobile.dev"}'
   unzip -q -o src-tauri/gen/apple/build/arm64/Joshua+.ipa -d /tmp/joshua-ipa
   xcrun devicectl device install app --device <phone> /tmp/joshua-ipa/Payload/Joshua+.app
   ```

   The `.dev` identifier keeps the final one free for the App Store account.
4. On the phone, the first time: Settings > General > VPN & Device Management > trust the developer.
5. The build writes your team and the `.dev` identifier into the Xcode project. Undo that before committing: `git restore src-tauri/gen/apple/joshua-app.xcodeproj/project.pbxproj`.

With a free Apple account the installed app stops opening after 7 days; install it again.

After changing `project.yml`, run `xcodegen generate` in `gen/apple`. The icon comes from `app/assets/icon-ios.svg`: 1024 px, no transparency.

Write down the time and memory shown under "Last separation", whether the phone gets hot, and whether the system closes the app.

## Building for Android

Needs Android Studio (SDK and NDK). `pnpm tauri android init`, then `pnpm tauri android dev`.

## App Store checklist

From Apple's documentation as read on 2026-12-30; read it again before submitting.

| Source | Requirement | State |
|---|---|---|
| Guideline 4.2.3 | Disclose the size and ask before downloading what the app needs | Done |
| Guideline 5.1.1 | Privacy policy in App Store Connect and in the app | Screen done; `PRIVACY.md` must be on `main` |
| Guideline 5.1.1 (iii) | Ask only for the data the task needs, with the system's picker | Songs and folders come from the system's picker; the app reads the chosen folder and no other |
| Guideline 5.1.2 | Permission before sharing data with third parties, AI included | Nothing is shared |
| Guideline 2.5.4 | Background modes only for their purpose | None used. Long separations: `BGContinuedProcessingTask` (iOS 26), never a silent audio stream |
| Guideline 2.5.14 | Consent and a visible sign while recording | Done: the system asks at the first recording; a red bar with the time and the level stays on the screen until the microphone is closed |
| Guideline 5.1.1 (ii) | Purpose strings match what the app does | `Info.plist` (shared with macOS) asks for the microphone, used only to record a take, and the camera, which the phone app does not use yet. The microphone text speaks of an audio interface: the phone needs its own, about recording yourself with a song |
| Guideline 3.1.1 | No license keys to unlock features | Cloud separation (own key) is not in the phone app |
| Guidelines 5.2.2, 5.2.3 | Authorisation for third-party services; no media downloads | Lyrics are not in the phone app; only the user's own files |
| Guideline 2.3.10 | No mention of other mobile platforms | Keep phone texts neutral |
| Guideline 2.1 | Complete and tested on a device | Remove the "beta" mark from the phone app before submitting |
| Privacy manifest | Collected data and required reason API | `ios/PrivacyInfo.xcprivacy`; compare with Xcode's privacy report |
| Third-party SDKs | Manifest for listed SDKs | ONNX Runtime links Abseil and Protobuf, both listed: check at the first upload |
| iCloud Backup | Exclude what can be made again | `ios/JoshuaPhone.m`; check on a device |
| Export compliance | Encryption questions | TLS comes from rustls, not from iOS: answer accordingly |
| Upcoming requirements | Xcode 26 and the iOS 26 SDK or later | Needs Xcode |
| App icon | 1024 × 1024, no transparency | Done |
