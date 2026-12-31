# Joshua+ on phones

The phone app is the same Tauri app as the desktop one, with its own screens (`app/src/lib/components/phone/`) and a small amount of phone-only code in `app/src-tauri/src/phone.rs`. iPhone and Android have the same screens and the same engine; only what asks the system for something is written twice, in Swift and in Kotlin.

Status: the prototype runs on an iPhone 16 Pro Max (iOS 27.3): engine download, import from the file picker and the inbox, separation, and playing. The first version is being written. The Android app does everything the iPhone app does, but it has only run in the emulator (Android 16): see "On Android".

## Trying it without a phone

```sh
cd app
pnpm phone        # the real app in a phone-sized window, with its own library
pnpm preview:ui   # only the interface: http://127.0.0.1:1421/?phone=1 (&engine=0: before the download)
                  # &state=song&whole=1: a song that is not separated
                  # recordings: see the parameters in preview/phoneTakes.ts
```

`pnpm phone` uses the identifier `app.joshuaplus.mobile`, which is also what turns the phone behaviour on (`phone::is_phone`). Its library never mixes with the desktop app's. What only the system can do has a stand-in there: a picked folder is an ordinary folder, sharing shows the file in the file manager, and the lock screen is missing.

The Simulator runs the real app, Swift included: `pnpm tauri ios build --debug --target aarch64-sim`, then `xcrun simctl install` and `launch`. It shows whether the app follows the lock screen, headphones and interruptions, but not everything: it keeps an app that has played awake after its sound session was closed (a minimal app does the same), and it opens the microphone of the Mac.

## What is different on a phone

- **A song is separated only when the user asks.** An import copies the file and finds the beat; the song then plays as a single track (`separator` is `"none"` in `project.json`). `stems::separate_song` works in the scratch area and `SeparatedStems::publish` puts the result into the song in one short step. If that song is playing, its sound does not change until the next pause or until the user taps the button.
- **Freeing space** (`stems::free_stems`, behind ⋯ in the song's title line) deletes the separated instruments and keeps the imported file, the recordings, the beat and the mixer settings (`freedTracks`), which come back with the next separation. It refuses if the imported file is gone, since the instruments could not be made again.
- **Instruments are 16-bit FLAC**, about 24 MB per minute of music for the six of them. The desktop app uses the same by default and can be set to 24-bit WAV (`StemFormat`); a phone has no such setting. Measured with a 4:10 song: 397 MB as WAV, 99 MB as FLAC, and the difference stays 82 dB below the music. Songs separated before this change keep their WAV files until the user converts them (`stems::copy_to_flac`): each copy is read back and compared before the WAV file is deleted. Recordings are always 24-bit WAV.
- **Two queues:** imports and separations run on their own threads, so adding songs does not wait for a separation. The queue is not saved: after the app closes, the songs are still there and can be separated again.
- **Separation** loads the network with `Footprint::Small`. ONNX Runtime's constant folding would otherwise peak at 4.7 GB. Measured with a 4:10 song: 1.49 GB and 60 s on an M4 Pro, 1.67 GB and 128 s on an iPhone 16 Pro Max. Phones with less memory have not been tried. Check with `cargo run --release -p joshua-ai --example bench -- <model-dir> <audio> <out-dir> auto small`. The session is freed once the queue is empty.
- **The engine is never downloaded without asking** (App Review Guideline 4.2.3). The app asks at the first separation; until then a separation fails with `model_missing`. Importing and playing do not need it.
- **The library** is the app's documents folder, looked up on every start because iOS moves it. Half-finished imports are cleared at start: phones close apps without warning.
- **Picked songs** arrive as `file://` (iPhone, already a temporary copy) or `content://` addresses (Android, copied by `Documents.kt` into an `import::PendingCopy`). iOS deletes its copy whenever it likes, so `import::take_copy` moves it into the library's scratch area as soon as it is picked: a queued song waits for its turn. Temporary copies are removed after the import; a file the user owns never is.
- **Export**: the button with the arrow in the song's title line opens "Share audio" (`PhoneExport.svelte`), which writes the mix to `Exports/` and opens the share sheet (`phone::share_export`). The user chooses between a 24-bit WAV and an M4A, as on the desktop (`mix_export.rs`). The M4A is AAC at 320 kbit/s, encoded by the phone (`SoundFile.swift`, `SoundFile.kt`) from a 16-bit WAV among the temporary files; on a computer the web view encodes it (`mixEncoder.ts`). Neither ever has less than 44.1 kHz, although a headset for calls plays at 8 to 24 kHz. Only finished files inside that folder can be shared. The files stay there until the user deletes them.
- **Folders of the user** (`joshua_core::catalog`, `src-tauri/src/catalog.rs`): the user chooses a folder in the system's picker, and Joshua+ lists its songs without copying them. Opening or separating one copies it into the library; the folder itself is never changed.
  - The list is `.joshua/catalog.json`: names, sizes, dates and the bookmark that opens the folder again. The bookmark never reaches the interface, the log or an error message; the interface names a folder by its id and a song by its path, and only paths that the system listed are accepted. A damaged file counts as an empty catalogue. At most 20 folders and 20,000 songs.
  - A folder is read when it is added and when the user asks for it, not at every start. Titles come from the file names: reading tags would download files that are only in the cloud.
  - A song has one row: in the library once it is there, in its folder before that. Every import notes the file's folder, path, name, size and date with the song's id, so a new title, a moved file, or a folder removed and added again does not matter. A file with a new size is offered as a new version and becomes a second song; the first one stays. A file nobody made a note of is compared byte by byte with library songs of the same size after the copy, before it could be imported twice.
  - `native.rs` reports `folder_denied` (choose the folder again), `folder_offline` and `file_gone`; other codes use the general texts. A bookmark that went out of date, because the folder was moved or renamed, is replaced before every scan and copy.
  - The interface renders only the rows near the screen (`VirtualRows.svelte`). Try it with `&folders=small|large|denied|offline` in the preview; `large` has 5,000 songs.
- **Playlists** are the desktop's folders: the same commands and the same `folders.json`, which older versions read as before. On a phone "folder" already means one that the system's picker opened, so the user's own ones are called playlists (Listas, Listen): they have an order and play through. A song is in one playlist at a time, as in the desktop app, and the screens that add songs say so.
  - *What plays next* is the list the open song was opened from (`lists.svelte.ts`), not the one on the screen. Coming back to the open song through the library changes nothing. A song that is taken out of its list while it plays keeps its place, so the list goes on from there (`queueAround`). Where a song was opened from is kept in the page's storage, because iOS may reload the page while the backend plays on, and no queue is sent before the library is read.
  - *Moving a song while something else writes it:* separations, takes and the autosave write a song's whole project file, and so does moving it. They all hold `AppState::current` for that (`src-tauri/src/library.rs`), so none undoes another. Nothing has to be refused: jobs, takes and the catalogue know a song by its id, which a move does not change. Only while recording is the open song's list fixed, like everything else about it.
  - *Sorting* (`SortableRows.svelte`) is done by a handle at the right of the row, so the rest of the row scrolls. The held row stays rendered however far the list scrolls. A tap on the handle or on ⋯ opens the same moves as buttons, for VoiceOver; a keyboard has the arrow keys. Try it with `&state=list&lists=many` in the preview: 402 songs, about 24 rows rendered.
- **Sound** starts with the first song that is played, not with the app, so opening Joshua+ does not stop other music. See "Playing with the phone locked".
- **The open song is read from disk while it plays** (`joshua_core::stream`); the desktop app keeps it decoded in memory. One thread decodes *pages*: 85 ms of every track, instruments and recordings, at the output rate. Finished pages go to the audio thread through a wait-free ring and come back through another. The audio thread only publishes where the playhead is and what loops, and the reader keeps the next 4 seconds ready, the start of the loop included.
  - *Together or not at all:* a page has all the tracks, so none can drift or drop out alone. If a page is late, the whole timeline waits in silence. `SharedState::underruns` counts this and the log mentions it; waiting after a seek does not count.
  - *Finding a place:* FLAC and WAV files say where every block belongs. Other formats (a song that is not separated) are indexed in the reader's spare time, so a jump in the first moments after opening one can take longer.
  - *Broken files:* a damaged block is silent. A file that ends early or cannot be read is silent from there on, and the log says so once.
  - *Exports* use the same reader and wait for it. They give the same samples as from memory.
  - Measured on an M4 Pro with six instruments of a 4:10 song, 44.1 kHz FLAC played at 48 kHz: 17 MB of memory (730 MB decoded), under 5 ms to open it, 1–3 % of one core while playing, 6 ms from a seek to the sound (10 ms at worst, also with every core busy), no underruns. The mastered export took 6.4 s. Not measured on a phone yet.
- **The screen of an open song** (`PhoneSong.svelte`) has three parts and shows one at a time: "Instruments" (`PhoneMix.svelte`), "Practise" (`PhonePractice.svelte`) and "Recordings" (`PhoneTakes.svelte`). The player stays below them, so recording and filming are one tap away from each. `songScreen.svelte.ts` keeps which part shows: another song begins with its instruments, and a finished recording or a video that is being made shows "Recordings".
  - *What is needed once in a while* is behind two buttons in the title line: sharing the audio, and ⋯ (`PhoneSongMenu.svelte`) with the song's name, its playlist, freeing space and deleting it. The metronome's tempo and sound are behind the gear on its line (`PhoneClick.svelte`); what moves the click onto the beat comes last there. What belongs to one recording is behind ⋯ next to it (`PhoneTakeSheet.svelte`).
  - *What is on* is listed above the player, whichever part turned it on (`PhoneActive.svelte`): speed and key, a part that repeats, solo, a muted song. A tap turns it off.
- **Mixing and practising** use the desktop's commands: pan, room, the song's and the master's volume, the metronome's tempo and sound, the loop, chords. What differs on a phone:
  - *Everything is off for a new take.* Pan ("Left and right") and room ("Ambience") are behind ⋯ next to the take; nothing of it runs by itself.
  - *Balance, tone and body* are only in the desktop app (`balance.rs`). A take that an earlier test version matched keeps its tone and body, with their controls, so that they can be turned off.
  - *A take goes up to +30 dB* (`project::MAX_TAKE_DB`), a stem to +6. A record is mastered and a take is not: three real drum takes needed 11.5 to 18.6 dB to be as loud as the record's drums, and 17 to 24 dB to be as loud as the whole record. Its hits are then up to 11 dB above what a device can play, so on phones the output has the look-ahead limiter of the exports (`Processor::with_limiter`) in place of the soft clipper. It delays the sound by 5 ms, which `note_output` adds, so takes stay in time.
  - *Lyrics* are what the user pastes. The desktop app also looks them up on LRCLIB (`lyrics_lookup.rs`); that part is not in the phone app, see Guideline 5.2.2 below. Lyrics that an earlier test version looked up stay.
  - *A part that repeats* goes on when a take is changed or chosen (`applySongView` sets it again, since loading the song ends it in the backend). While the microphone is open it rests, and the part stays for later.
  - *The chart of bars* (`PhoneBars.svelte`, opened from "Practise", also by "Repeat a part") shares its logic with the desktop's (`barMap.ts`). A tap goes to a bar. Touch and hold the first bar of a part, then tap its last one, and it repeats; a button does the same without holding. Dragging over the bars only scrolls. The chart follows the song, except for 4 seconds after the user scrolled it, while a part is chosen and while a keyboard is in it. It renders the rows near the screen: 93 of 479 bars of a 20-minute song. A song without a beat is divided by time.
  - *How loud a bar is* comes from the imported file (`song_loudness`), not from the mixer as on the desktop: a phone keeps no waveforms of the instruments. The file is read packet by packet when the chart opens. Measured on an M4 Pro with AAC files: 0.24 s for 4 minutes and 1.2 s for 20 minutes, under 4 MB for the whole process. The chart is there before that. Not measured on a phone yet.
- **How to use the app** is behind a button at the top of the library (`PhoneHelp.svelte`), never in the way. A library without songs also offers the first steps. A topic is a few cards to swipe (`HelpCards.svelte`), each with a picture of what to touch, drawn by `HelpPicture.svelte`, and at most 200 characters. `tab` in a picture shows in which part of a song's screen it is.
  - *The texts* are in `src/lib/help/phone/`. A button is written as its key, `{phone.import}`, so the guide always calls it what the screen does.
  - *What differs on iPhone and Android* has a text for each. A phone never shows the name of the other system (App Store guideline 2.3.10); a test looks after that.
  - *A new feature* needs a card here, and a picture in `TOPICS`.
- **Left out for now:** MIDI, several inputs at once, cloud separation, update check.

## Practising at another speed or in another key

A song plays at 50 to 150 % of its speed in its own key, and up to six semitones higher or lower at its own speed, or both, while it plays (`PhoneSpeed.svelte`, `practice::set_practice`, `joshua_core::practice`). Only the phone app has this: `player::stream_session` prepares the session for it (`Session::for_practice`, 1.3 MB). Without that, and at 100 % in the original key, the mixer runs the code it always did: 31 minutes of random blocks gave the same bits as before.

- **For practising only.** Speed and key are atomics in `SharedState`, not in `project.json`. They stay while the song is open, also when the microphone opens it again. Another song starts as it is, so a list that goes on by itself does too.
- **A recording is always at the original speed and key.** `recorder::arm`, where every recording starts, puts them back, and `set_practice` refuses until it ends. "Practise", "Recordings" and the camera screen say so before. Exports and videos have a `SharedState` of their own, which nobody changes. After the recording the song stays as it is.
- **What is stretched:** two buses at most. The mixer applies volumes, pan, tone and room first and mixes everything that plays notes into one, and the drums into the other. Drums keep their key: they are tuned to sound like drums, not to the song. A song that is not separated is one bus, drums included.
- **Takes** follow the speed. With another key they follow too, unless they are drums, which `StreamTrack::are_drums` tells from the sound when the song is opened (25 ms a take): the share of strokes in the energy, and cymbals. It was right for 29 instruments of six songs and three takes.
- **The metronome** and its count-in are not stretched. Their beats are placed anew: over four minutes every click is within 0.03 ms of its beat in the song, at every speed.
- **How it is stretched** (`practice/stretch.rs`): a phase vocoder that follows the ridges of the spectrum (phase gradient heap integration, Průša and Holighaus 2017), with the same correction left and right. Before every attack the sound is cut and starts anew with the original samples, so the first milliseconds of a stroke are exactly the recorded ones. Another key is stretching plus resampling; the envelope of the spectrum stays, so voices do not sound like cartoons.
- **The position is the one that is heard.** The stretcher takes song from ahead instead of delaying it, so there is nothing to add: bars, lyrics, chords, the lock screen and the end of the song are right, and play, pause, a jump and the click are immediate. The price is that a fader is heard later: 70 ms at 70 %, 105 ms at 50 %, 45 ms at 130 %. Chords are shown in the key that is heard. The lock screen gets the speed as its playback rate, since iOS counts the seconds itself.
- **Loudness** stays within 1 dB. The peaks of a record that was limited to the last bit grow by 3 to 5 dB, because stretching moves the partials against each other; the limiter of the phone's output catches them.

Measured against signals that can be played at the other speed for real, at 70 %: the first 5 ms of drum strokes correlate 1.00 with the original (Signalsmith Stretch 0.71), are at most 0.2 ms from their place (9.6 ms) and have no echo before them (45 dB below; 18 dB); the spectrum of a voice is 2.6 dB from the truth (3.9 dB). With six instruments at 48 kHz on an M4 Pro, per second of sound: 0.9 ms as it is, 17 ms at 70 or 130 %, 20 to 26 ms with another key as well, 9 to 15 ms for a song that is not separated. 99.9 % of the 10 ms blocks took less than 0.5 ms, and a jump at most 0.7 ms.

To try on a real phone: whether it sounds good, with headphones, at 70 % and three semitones lower; an hour of it with the phone locked, for the battery and `underruns` in the log, also with Bluetooth headphones and next to a separation; and the clock of the lock screen at 50 and 150 %.

## Recording on a phone

The musician plays along and records with one input: the phone's microphone, a headset or an audio interface. The recorder is the desktop's (`recorder.rs`): the same capture, the same alignment to the song's clock, and the same rule that a take is saved as it arrived. A phone take begins without room, tone, body or a level of its own, and is not balanced by itself. What only the phone does is in `app/src-tauri/src/takes.rs` and `microphone.rs`:

- **Opening the microphone.** The first recording asks for permission (`native::request_microphone`). Every recording changes the audio session (`native::set_recording_session`), starts the output again, because its rate and latency may be others now, and opens the system's input. The microphone is closed when the recording ends. Input and output may run at different rates; under 32 kHz (some Bluetooth headsets) the screen says that the quality is low.
- **Choosing the input.** The screen "Record with", opened from "Recordings", is a sound check: the microphone is open, every channel shows its level, and nothing is recorded. iOS lists what is connected only in a recording session, so this cannot be a plain setting. The choice is kept for each input (`phone_inputs` in the settings), and an interface that comes or goes is followed. Without a choice, or while the chosen one is missing, the interface that plays the song comes first; without an interface iOS chooses. The sound check ends when nobody sees the app.
- **An interface and a webcam on one hub.** By itself iOS records from the webcam. `SoundSession.start` chooses the input while the session is stopped, and iOS follows: measured on an iPhone 16 Pro Max (iOS 27.3.1) with a Scarlett 2i2 and a Logitech C920, every change between the two and the phone's own microphone took 1.5 s. The type of a port says little: on that hub the Scarlett is "Headphones" with a wired microphone, and only the webcam is USB audio. So the interface is known by its name, which its output and its input share.
- **Limits.** Calls to the system's sound have a time limit (`native/bridge.rs`, `PATIENCE` in the engine), after which the screen says that the sound does not respond. The log says what is asked of iOS before it is asked.
- **Channels.** iOS gives an app two input channels unless it asks for all of them (`setPreferredInputNumberOfChannels`). One channel or a pair of neighbours is recorded; until the user chooses, the first two.
- **What arrives is on disk at once.** The sound and the markers for the alignment go to `.joshua/recordings/<id>/` (`capture.rs`), readable up to the last half second at any moment. The folder is removed only once the take is saved, or when the user deletes it.
- **The phone can end a recording.** A thread looks at it four times a second and saves it when the song ends or is paused, when no sound arrives for 1.5 s (a call), when the headphones or the microphone change, when the disk is full, and after the app was stopped in the background.
- **After a closed app** the next start saves what was recorded and says so. It tries once: if that fails, or closes the app again, the recording stays in the list of unsaved ones, where the user can try again or delete it.
- **Earlier takes are kept** (`joshua_core::takes`), up to 5 for a song (`limits.rs`); then the user has to delete one to record again. It is asked before recording only: what was played is always saved, and a song that has more keeps them. One take plays with the song. The desktop app keeps up to 10 recordings of a song the same way, with one take playing for each input; inputs recorded together count as one recording. `project.json` lists only that one, in the format it always had. The others are in `takes/history.json`, with how far the user moved each one in time. The history is written before the project, and every kept file has a name (`rec-<time>-<start>-<id>.wav`) that no other version writes to and that is enough to find it again if the history is damaged. An older app opens such a song with the take that is heard and leaves the rest alone.
- **Timing.** iOS says when each block of sound leaves the phone and when each one was captured, on one clock. The output notes where the song is on that clock (`SharedState::note_output`), and every block that comes in is marked with the song frame that left the phone at that moment. What is left to add is the delay of the devices themselves, which iOS reports (`soundDelay`). For whatever is connected to the socket half a block is taken off again (`SoundDelay::total`): with a Yamaha AG06MK2 and blocks of 23 ms a take came 11 ms early without that. The way of the desktop app, playhead and buffer sizes, placed the first takes on an iPhone too early: 41.5 ms with a Scarlett 2i2, 42.8 ms with a Yamaha AG06MK2, measured from the song that leaked into them. The log says for every take which devices were used, their delay, and how far the playhead was ahead. What iOS does not know (above all Bluetooth) is corrected by hand, up to 300 ms in steps of 5, behind ⋯ next to the take; the sound on disk does not change. The desktop app does the same in its list of recordings. `record_offset_ms` is where new takes start.
- **Speaker.** Without headphones the microphone also records the song. "Recordings" says so before the first take, and nothing is done to the sound.

To measure on a real phone, since nothing here can: how late a take is with the built-in speaker and microphone, with a wired headset and with Bluetooth (record the metronome from the speaker, or tap along; compare with the click in the take); the rate each headset gives; that an interface shows all its channels, and where the song is heard when the phone's own microphone is chosen with an interface connected; how long the microphone takes to open; and that a call, the lock screen, unplugging the headphones, and closing the app from the app switcher each leave a take.

## Filming on a phone

The camera screen records a take like any other and films meanwhile (`app/src-tauri/src/camera.rs`, `Camera.swift`). The camera delivers only pictures; the sound is the take's, from the input the user chose. Front and rear camera change with a button before the recording, the front one first.

- **The picture** lies behind the web view, which is transparent on that screen. It shows everything that is filmed, mirrored for the front camera; the film is not mirrored. The film is upright as the phone is held, also with the rotation of the screen locked, and keeps its shape until it ends.
- **The film** is HEVC, 1080p with 30 pictures a second, about 60 MB per minute, without sound (`VideoFile.swift`). It is written to the recording's folder in pieces of a second, so a closed app loses at most the last one, and moves to the song's `video` folder with the take (`joshua_core::take_video`). Deleting the take deletes it; it can also be deleted alone.
- **Timing.** Pictures carry the time of the phone's clock. While the song plays, that clock is compared 20 times a second with the song time that is heard (from the clock of the sound hardware, as for the take), and the middle of all comparisons says where film and song meet. When the user moves the take, the film moves with it.
- **The end.** The camera is gone when the app leaves the screen or a call comes in: then the recording ends too, and what there is is saved.
- **The video to share** is made afterwards, as often as the user likes: the film and the mix as it is then, mastered and without the click, as MP4 with AAC in the Exports folder. What it looks like is the user's choice; see below.

Measured on a Mac with synthetic pictures and sound: 360 of 360 pictures written, sound and picture of the finished video within 0.02 ms, 11 of 12 seconds readable after a kill. Measured in the Simulator with the whole app, a stand-in camera that paints the time into its pictures and a song of clicks: picture and sound within 1 ms over 11 seconds, also after the take was moved by 100 ms. The Simulator left out 49 of 422 pictures; the log says after every film how many were left out (`filmed … pictures, … left out`).

On an iPhone 16 Pro Max, a song of 3:55 with a Yamaha AG06MK2 gave 7056 pictures, none left out, one every 33.3 ms, upright in landscape.

To check on a real phone: that the hands match the sound (built-in speaker, wired headset, USB interface), both cameras upright in every position of the phone, a take of several minutes (heat, dropped pictures), and "Save Video" in the share sheet.

### Format, texts and cut of a video

"Make the video" is offered in "Recordings" after filming, behind ⋯ next to a filmed take, and in "Share audio". It opens a screen with a picture of the video above and the choices below it (`PhoneVideoEdit.svelte`, `videoEditor.svelte.ts`). Film and take never change: every video starts from them again, and gets a name of its own (`new_export_path_in`), with the format in it.

- **Who does what.** `joshua_core::video_edit` decides everything that can be decided with numbers: the crop, where each text goes and how large it is, the bit rate, and what a cut leaves. It gives a `Look`, in pixels. The system only draws it (`VideoLook.swift`), so a second system draws the same video. `app/src-tauri/src/film_video.rs` has the commands and joins it all.
- **As filmed, without texts,** the pictures are copied without a new encoding. This is the default, and a cut does not change it. A copy can only begin at a key frame, and the film has one every half second, so it begins up to half a second before the cut, in silence. Hiding those pictures instead would be exact only in apps that respect an edit list; others would play the sound out of time.
- **Formats** are those of the desktop's studio: 16:9, 9:16, 1:1 and 4:5. The picture fills them without bars, and the user chooses which part stays.
- **Texts** are the desktop's: cover, song, artist, and a line of the user's own, all off at first. A long one gets smaller, down to three quarters, and is then cut with an ellipsis. Core Text sets every script and finds emoji. A full-screen picture (9:16) has them at the top and larger, because the lower third and the right edge belong to the buttons of Reels, Shorts and TikTok; the limits are the widest that are published for the three, by Google for Shorts and by others for the rest.
- **Encoding.** H.264 High at 30 pictures a second, 12.4 Mbit/s at 1080p, a key frame every second: a format that YouTube, Instagram and TikTok all take. Without B-frames, or the file would need a hidden start. The times of the pictures are those of the film. Nothing converts colours.
- **The sound** is 48 or 44.1 kHz whatever the song plays at now. A headset for calls has less, where AAC of this quality does not exist, and an audio interface may have more than the other apps take.
- **The cut** is made on the outline of the take, which shows where the musician begins and ends (`wav_outline`; a phone keeps no waveforms of the song), from bar to bar if the song has a beat, and leaves at least 3 seconds. Where the user cut within the music, the sound rises in 20 ms just before the cut, so that the beat on it is untouched, and falls in the last 60 ms. An end that the user did not cut is left as it is: nothing changes the sound without being asked.
- **The picture above** is one picture of the film, drawn by the code that draws the video. One is asked for at a time, and only the last place of a moving finger counts. The film never passes through the web view.
- **What is kept:** format, texts and the user's line (`phone_video` in the settings), not the cut and not the part of the picture.
- **Leaving the app.** iOS takes the graphics chip and the encoder from an app that nobody sees. A video that is being drawn is stopped, and begins again when the app is back, up to five times; the sound is not made again. A copy goes on for as long as iOS allows. A video is made in a folder of its own among the temporary files and moves to the exports only when it is finished. If iOS closes the app meanwhile, the folder is cleared at the next start, and the exports never hold a broken file.

Measured with a synthetic film that carries its time in every picture and a song of clicks:

- In the whole app in the Simulator, five kinds of video (copied, copied and cut, 9:16 with texts and cut, texts only, 16:9 after leaving the app in the middle): every picture there and at its time, and sound and picture within 0.05 ms from the first second to the last. The sound of a cut is silent up to 20 ms before it and falls to nothing at the end.
- A 1080p film of 4 minutes, pictures and encoding alone, on a Mac with 14 cores: 1.4 s copied (243 MB) and 33 s drawn (377 MB), with 56 and 120 MB of memory at most. In the Simulator with the debug build, sound included: 5 s copied, 49 s as 1:1, 98 s as 9:16 with all texts.
- A drawn picture against the film: 43 dB (PSNR), SSIM 0.986. In the Simulator, the picture above takes 50 to 190 ms.
- The app killed during a video: the exports had only the finished ones, and the next start cleared the rest.

To try on a real phone: how long a video of a whole song takes and how warm the phone gets; leaving the app and locking the phone meanwhile; that the beginning and the end of a cut sound clean; that the texts are clear of the buttons in Reels, Shorts and TikTok; and that these apps accept the files.

## What the system does for the app

`app/src-tauri/src/native.rs` has every function that asks the system for something. On a phone they reach Swift or Kotlin through a small Tauri plugin of our own, `crates/joshua-phone`; `native/bridge.rs` is the same for both, and on a computer `native/stand_in.rs` answers. Both sides have one file per subject and no state that Rust could read elsewhere. What follows is the iPhone's side; for the other one see "On Android". Our Rust code stays free of `unsafe`: Tauri's plugin macro makes the call.

- **Folders of other apps** (`Folders.swift`): the user picks a folder once and the app keeps a bookmark. A list has at most 5,000 songs, 12 folders deep, out of 50,000 entries looked at; hidden files, links and packages are left out, and files that are only in the cloud are listed under their real names. Copying one downloads it first, up to 1 GB.
- **A provider that does not answer** never holds a caller for ever (`Patience.swift`): listing and copying give up with `folder_offline` after 60 seconds in which nothing moved, or 5 minutes if the provider does not say how far a download is. There is no limit to the whole time, and time in which iOS had stopped the app does not count. A failed copy leaves no file behind.
- **The recording session** uses the mode `measurement`: iOS then leaves the microphone alone (no automatic gain, no filters), and the built-in speaker plays more quietly meanwhile. Bluetooth headphones keep playing in full quality, and the phone's own microphone records.

## Playing with the phone locked

The interface sleeps as soon as the phone is locked, so a thread of the backend does what playing needs (`phone_player.rs`):

- **The lock screen** shows a song from the first time one is played. It is told only what it cannot know: iOS counts the seconds by itself, at the speed the song is practised at. Its buttons use the same functions as the app's.
- **The list goes on.** The interface says which songs surround the open one (`set_play_queue`), see "Playlists"; the thread opens the next one and sends `song-changed`. An interface that wakes up asks for the open song (`current_song`).
- **The sound output is open only while something is heard.** It closes 2 seconds after a pause, and at once when headphones are unplugged or a call comes in. With the app out of sight the sound session is closed too, so nothing keeps a paused app awake (App Review Guideline 2.5.4). Everything that starts to play calls `PhonePlayer::started`, which opens the output without a delay.
- **An output is replaced only if it stopped delivering sound.** iOS reports a change of headphones as an error although the stream plays on, and a gap would ruin a take.
- **While recording,** the lock screen can pause but not leave the song.
- **Separation waits** while nobody sees the app, even if a song plays: iOS closes apps that work that hard in the background, and the music would stop with them.

To try on a real phone: the buttons on the lock screen, in Control Center and on headphones; a call and Siri during a song; Bluetooth headphones that come and go; a list that goes on for ten minutes with the phone locked; the first Play after a long pause with the phone locked; and in the battery settings, no background activity for a paused app.

## On Android

The Kotlin side is `crates/joshua-phone/android`, the app around it `app/src-tauri/gen/android`. It answers the same commands as the Swift side, so everything above holds unless this section says otherwise.

- **Android 10 (API 29) is the oldest version.** From there on AAudio gives usable times for its blocks, a foreground service has a type, and Google still updates the web view, which shows the whole interface. 64-bit ARM only: a phone that cannot run it could not separate a song either.
- **The library is private to the app** (`files/library`): no other app sees it, and it goes when the app is uninstalled. So what the user makes has to leave through the share sheet, where Joshua+ itself offers "Save on this phone" (the system's "save as"). Exports and videos are only copies: the next start deletes those older than a day (`phone::clear_exports`), and the texts say so (`privateLibrary`).
- **Backup.** Google keeps at most 25 MB of an app and nothing at all of one that has more, so only the settings go there. A new phone gets the library over a cable or Wi-Fi, without the separation engine (`res/xml/backup.xml`).
- **Folders** (`Folders.kt`): the system's picker, and its lasting permission to read. Android does not give away the whole storage nor the folder Download itself, only folders inside it.
- **Songs from other apps** (`Sharing.kt`): "Open with" and "Share" with one or several songs.
- **Playing on** (`NowPlaying.kt`, `PlayerService.kt`): a media session shows the song on the lock screen and takes the buttons of headphones. A foreground service of the type `mediaPlayback` runs only while something plays, `microphone` only during a recording. Its notification belongs to a media session and needs no permission, so none is asked for. When the app is swiped away, the sound ends.
- **Other sounds** (`SoundSession.kt`): the audio focus is taken with the first song. A call pauses the song, which goes on afterwards; unplugged headphones pause it. A take goes on while the phone rings, and is saved when the call is answered.
- **The back gesture** does what the back button on the screen does: `back.ts` follows it to the last button marked `data-back`, so a new screen only has to mark its own. On the first screen the app goes to the background and stays open.
- **The edges.** The app draws behind the system's bars. Not every web view tells a page how wide they are, so `MainActivity.kt` keeps the page clear of them.
- **The microphone** (`Inputs.kt`): the user chooses among the phone's own, headsets and USB devices, under names that stay the same when they are connected again. Bluetooth microphones are left out: they would turn the headphones into a telephone. AAudio records from its source "voice recognition", for which Android demands that noise reduction and automatic gain are off ([CDD 5.4.2](https://source.android.com/docs/compatibility/16/android-16-cdd)); if a phone puts an effect there all the same, it is switched off and the log says so. The source "unprocessed" would leave more room for very loud sounds, by about 18 dB, but cpal cannot choose it.
- **Timing of takes.** AAudio gives the time at which a block is heard and at which one was recorded, on the clock of `System.nanoTime`, with the devices' own delay in it. So `soundDelay` adds nothing. Streams run in the normal mode: nobody listens to themselves through the app, and the low-latency mode costs battery and brings a dependency with another licence.
- **The camera** (`Camera.kt`, Camera2) paints on a surface behind the web view and on the encoder. The film is H.264, about 90 MB per minute: every Android phone can write it and every app can read it, which is not so with HEVC. `FilmFile.kt` writes it itself, in fragments of half a second: Android's `MediaMuxer` puts the index at the very end, and a film without it is lost when the app is closed. `FilmReader.kt` reads it, because Android's extractor would pass all pictures before the wanted one.
- **Videos** (`Video.kt`, `Drawing.kt`, `Painter.kt`, `VideoLook.kt`): copied pictures go straight into the new file. Drawn ones are decoded, painted with OpenGL as the `Look` says, and compressed again, each with its own time. An enlarged part is drawn with a Catmull-Rom filter, which stays sharp. The encoder's silence at the start of the sound is left out of the file, so no app has to know about it. Android lets the app go on drawing while nobody sees it, as long as it does not need the memory.

Measured in the emulator (4 cores of an M4 Pro, 6 GB):

- Separating a song of 4:00: 142 s and at most 1.51 GB in a release build. Other phones will differ a lot.
- Playing a separated song: six instruments take 12% of one core and 87 MB. The sound stream runs 25 ms after the tap.
- The times of input and output agree over a take to 0.03 ms.
- A film of 40 s with uneven times and its number in every picture, made into seven kinds of video (copied, cut, every format, with texts): all pictures there and in order, their times exact, and the clicks of the song 0.02 ms from their place. No file has a hidden start. A video of 38 s took 3 s copied and 15 s as 9:16 with texts; one picture for the preview 0.15 to 0.19 s.
- Closed by force while filming: 8.0 s of film left, and the take was saved at the next start.

The emulator's graphics turn films into colours by the rule for standard definition, so drawn videos are a little pale there. Its microphone is silent and its cameras are drawings.

To try on a real phone: everything listed above for the iPhone, above all how a take lies to the song with the speaker, a headset and a USB interface; loud drums on the phone's own microphone; which channels an interface shows; that a drawn video has the colours of the film; both cameras in every position of the phone; the time and the heat of a separation; and whether the maker's battery settings stop a song while the phone is locked.

## Building for iPhone

Needs Xcode 27 or later with the iOS platform, `xcodegen`, and the phone in Developer Mode. The project in `src-tauri/gen/apple` is committed: do not run `tauri ios init` again unless Tauri asks for it, and then restore the `../../ios` source (privacy manifest and translated permission texts), the script "Drop the camera text", the extra frameworks in `project.yml` and the icons.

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

After changing `project.yml`, run `xcodegen generate` in `gen/apple`, without the folder `Externals` that a build leaves there. It also cuts `joshua-app_iOS/Info.plist` down to what `project.yml` says; the next build adds the rest again from `Info.plist` and `Info.ios.plist`. The icon comes from `app/assets/icon-ios.svg`: 1024 px, no transparency.

Write down the time and memory shown under "Last separation", whether the phone gets hot, and whether the system closes the app.

## Building for Android

Needs the Android SDK (platform 36, build tools 36.0.0), NDK 29.0.14206865 and a JDK of version 17 or later, with `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME` set. The project in `src-tauri/gen/android` is committed: do not run `tauri android init` again.

1. `rustup target add aarch64-linux-android`
2. Build and install, from `app`:

   ```sh
   pnpm tauri android build --debug --apk --target aarch64
   adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
   ```

3. `./gradlew :joshua-phone:lintDebug :app:lintArm64Debug` in `gen/android` checks the Kotlin code; CI does the same.

A debug build has over 800 MB, nearly all of it debug symbols; a release has 37 MB.

Android takes an update only if it is signed with the same key. A debug build is signed with the key of the computer that built it (`~/.android/debug.keystore`), so stay with one computer: otherwise the old app has to be uninstalled first, and the library with all recordings goes with it.

A release: `pnpm tauri android build --aab --target aarch64` for Google Play, `--apk` for anything else. It comes out unsigned. The key to sign it with never belongs into this repository; `key.properties` and `keystore.properties` are ignored. Every update has to be signed with the same key, so with Google Play let Google keep the final one (Play App Signing) and use a key of your own for the upload.

To try an optimised build on somebody's phone, give it a name of its own, so that it can stand beside the app of the store and leave it alone, and sign it with the debug key:

```sh
JOSHUA_ANDROID_ID_SUFFIX=.dev pnpm tauri android build --apk --target aarch64
$ANDROID_HOME/build-tools/36.0.0/apksigner sign --ks ~/.android/debug.keystore --ks-pass pass:android \
  --out joshua-dev.apk src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk
adb install -r joshua-dev.apk
```

The app contains only libraries of AndroidX, Google's Material components, Jackson (from Tauri) and Kotlin's own, all under the Apache License 2.0, next to the C++ library of the NDK (Apache 2.0 with the LLVM exception).

## App Store checklist

From Apple's documentation as read on 2026-12-30; read it again before submitting.

| Source | Requirement | State |
|---|---|---|
| Guideline 4.2.3 | Disclose the size and ask before downloading what the app needs | Done |
| Guideline 5.1.1 | Privacy policy in App Store Connect and in the app | Screen done; `PRIVACY.md` must be on `main` |
| Guideline 5.1.1 (iii) | Ask only for the data the task needs, with the system's picker | Songs and folders come from the system's picker; the app reads the chosen folder and no other |
| Guideline 5.1.2 | Permission before sharing data with third parties, AI included | Nothing is shared |
| Guideline 2.5.4 | Background modes only for their purpose | `audio`, for playing, and for a take recorded with it: the output and the session close when nothing is heard. Check on a device that a paused app is suspended. Separation waits while the app is out of sight; to go on: `BGContinuedProcessingTask` (iOS 26), never a silent audio stream |
| Guideline 2.5.14 | Consent and a visible sign while recording | Done: the system asks at the first recording and at the first video; a red bar with the time and the level stays on the screen until microphone and camera are closed |
| Guideline 5.1.1 (ii) | Purpose strings match what the app does | The phone app has its own texts for the microphone, the camera and adding to Photos ("Save Video" in the share sheet), in three languages (`Info.ios.plist`, `ios/*.lproj`) |
| Guideline 3.1.1 | No license keys to unlock features | Cloud separation (own key) is not in the phone app |
| Guidelines 5.2.2, 5.2.3 | Authorisation for third-party services; no media downloads | Done: no lyrics lookup in the phone app (`lyrics_lookup.rs` is compiled for computers only). To bring it back: register the app in LRCLIB's developer portal and give App Review the authorisation document it issues; LRCLIB says nothing about the rights to the texts themselves (5.2.1). Media: only the user's own files |
| Guideline 2.3.10 | No mention of other mobile platforms | Keep phone texts neutral |
| Guideline 2.1 | Complete and tested on a device | The phone app has no "beta" mark |
| Guideline 2.4.1 | iPhone apps should run on iPad whenever possible | The app is for the iPhone only (`TARGETED_DEVICE_FAMILY`), and an iPad shows it as it is on an iPhone: the library looks right in the simulator; try the other screens there before submitting. A layout for the iPad can come later; a device once supported cannot be given up |
| Store texts and pictures | Three languages, no real songs | `docs/app-store.md` |
| Privacy manifest | Collected data and required reason API | `ios/PrivacyInfo.xcprivacy`; compare with Xcode's privacy report |
| Third-party SDKs | Manifest for listed SDKs | ONNX Runtime links Abseil and Protobuf, both listed: check at the first upload |
| iCloud Backup | Exclude what can be made again | `Backup.swift` in `crates/joshua-phone`; check on a device |
| Export compliance | Encryption that is not part of iOS needs a declaration for France | Done: on an iPhone TLS comes from iOS (`joshua_ai::tls`), `ITSAppUsesNonExemptEncryption` is `false`. Keep rustls and ring out of the iPhone app: `cargo tree -p joshua-app --target aarch64-apple-ios -i ring` |
| Guideline 2.1, memory | iOS closes an app that takes too much | `phone::check_memory` refuses to separate where 1.55 GB are not free; try it on an iPhone with 3 or 4 GB |
| Guideline 2.5.19 | No hidden features | The cloud service of the desktop app is not compiled into the phone app |
| Upcoming requirements | Xcode 26 and the iOS 26 SDK or later | Builds with Xcode 27 and the iOS 27 SDK |
| App icon | 1024 × 1024, no transparency | Done |

## Google Play checklist

From Google's documentation as read on 2026-12-30; read it again before submitting.

| Source | Requirement | State |
|---|---|---|
| [Target API level](https://developer.android.com/google/play/requirements/target-sdk) | New apps and updates target Android 16 (API 36) | Done |
| [16 KB pages](https://developer.android.com/guide/practices/page-sizes) | Native libraries work with memory pages of 16 KB | Done: both libraries are aligned to 2^14, also inside the APK. Check a release with `zipalign -c -P 16 -v 4` |
| [Foreground services](https://support.google.com/googleplay/android-developer/answer/13392821) | Declare each type in the Play Console, with a video of its use | To do: `mediaPlayback` (a song plays on with the phone locked) and `microphone` (a recording goes on with the phone locked). Both only [for their purpose](https://developer.android.com/develop/background-work/services/fgs/service-types) |
| [Photos and videos](https://support.google.com/googleplay/android-developer/answer/14115180) | No access to all of them if a picker is enough | Done: no permission for files at all; the system's pickers only |
| Permissions | Ask when the feature is used | Done: microphone at the first recording, camera at the first film. [No notification permission](https://developer.android.com/develop/ui/views/notifications/notification-permission): a media session needs none |
| [Data safety](https://support.google.com/googleplay/android-developer/answer/10787469) | Fill in the form, with a link to the privacy policy, even if nothing is collected | To do: sound and pictures stay on the phone, which does not count as collecting. |
| Privacy policy | In the store and in the app | Screen done; `PRIVACY.md` must be on `main` |
| [Backup](https://developer.android.com/identity/data/autobackup) | Leave out what is large or can be made again | Done: see "On Android" |
| [Tests before the release](https://support.google.com/googleplay/android-developer/answer/14151465) | A personal developer account from after November 2023 needs a closed test with 12 people for 14 days | To do |
| Services of others | Rights to what the app shows | Done: no lyrics lookup, as for the App Store |
| Signing | An app bundle, signed with a key for uploads | To do: "Building for Android" |
