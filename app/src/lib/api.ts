// Typed, single point of contact with the Rust backend.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ApiError,
  CameraView,
  DrumHit,
  DrumPad,
  DesktopEntryStatus,
  DevicesChanged,
  UpdateInfo,
  DrumState,
  ExportList,
  InputDeviceView,
  InputPatch,
  InputView,
  AppInfo,
  DeviceView,
  Folder,
  FolderColor,
  JobUpdate,
  LeftRecordings,
  Listening,
  MetronomePatch,
  RecordingResult,
  SavedTake,
  TakeFinished,
  TakeList,
  TakeStarted,
  MixFormat,
  MixView,
  BalanceResult,
  LevelResult,
  SeparatorChoice,
  SongSummary,
  SongView,
  StemFormat,
  TempoEdit,
  TempoMode,
  BeatAnalysis,
  CatalogFolder,
  CatalogScan,
  ChordChart,
  ClipTiming,
  SavedClip,
  Lyrics,
  OpenFilm,
  TrackPatch,
  TransportTick,
  VideoEdit,
  WavStems,
} from "./types";

export function isApiError(e: unknown): e is ApiError {
  return typeof e === "object" && e !== null && typeof (e as ApiError).code === "string";
}

export const api = {
  appInfo: () => invoke<AppInfo>("get_app_info"),
  setLocale: (locale: string) => invoke<void>("set_locale", { locale }),
  setSeparator: (separator: SeparatorChoice) => invoke<void>("set_separator", { separator }),
  setWorkspace: (path: string, moveLibrary = false) => invoke<string>("set_workspace", { path, moveLibrary }),
  setExportDir: (path: string | null) => invoke<string | null>("set_export_dir", { path }),
  listSongs: () => invoke<SongSummary[]>("list_songs"),
  renameSong: (id: string, title: string) => invoke<string>("rename_song", { id, title }),
  importFiles: (paths: string[], folder: string | null) => invoke<number[]>("import_files", { paths, folder }),
  /** Phone app: what the system's file picker returned (paths or addresses). */
  importPicked: (files: string[]) => invoke<number[]>("import_picked", { files }),
  /** Phone app: separates the instruments of a song, or deletes them. */
  separateSong: (id: string) => invoke<void>("separate_song", { id }),
  freeSongSpace: (id: string) => invoke<void>("free_song_space", { id }),
  /** Phone app: the user's folders. Adding one asks the system for it, and
   *  gives `null` if the user gave up; `reopen` replaces a folder. */
  addCatalogFolder: (reopen: string | null) => invoke<CatalogScan | null>("add_catalog_folder", { reopen }),
  listCatalog: () => invoke<CatalogFolder[]>("list_catalog"),
  rescanCatalogFolder: (id: string) => invoke<CatalogScan>("rescan_catalog_folder", { id }),
  removeCatalogFolder: (id: string) => invoke<void>("remove_catalog_folder", { id }),
  /** Copies the song into the library (seconds, or longer from the cloud). */
  importCatalogSong: (folder: string, path: string) => invoke<string>("import_catalog_song", { folder, path }),
  listFolders: () => invoke<Folder[]>("list_folders"),
  createFolder: (name: string, color: FolderColor) => invoke<Folder>("create_folder", { name, color }),
  updateFolder: (id: string, name: string | null, color: FolderColor | null) =>
    invoke<Folder>("update_folder", { id, name, color }),
  deleteFolder: (id: string) => invoke<void>("delete_folder", { id }),
  moveSong: (id: string, folder: string | null) => invoke<void>("move_song", { id, folder }),
  reorderFolder: (id: string, order: string[]) => invoke<string[]>("reorder_folder", { id, order }),
  downloadModel: () => invoke<void>("download_model"),
  setCloudKey: (key: string) => invoke<number>("set_cloud_key", { key }),
  clearCloudKey: () => invoke<void>("clear_cloud_key"),
  cancelJob: (id: number) => invoke<boolean>("cancel_job", { id }),
  deleteSong: (id: string) => invoke<void>("delete_song", { id }),
  loadSong: (id: string) => invoke<SongView>("load_song", { id }),
  /** Phone app: the songs around the open one, for a phone that is locked. */
  setPlayQueue: (songs: string[], autoAdvance: boolean) => invoke<void>("set_play_queue", { songs, autoAdvance }),
  /** Phone app: the open song at another speed (1 is its own) and `key` semitones higher. */
  setPractice: (speed: number, key: number) => invoke<void>("set_practice", { speed, key }),
  /** Phone app: the song the backend has open. */
  currentSong: () => invoke<SongView | null>("current_song"),
  play: () => invoke<void>("play"),
  pause: () => invoke<void>("pause"),
  seek: (seconds: number) => invoke<void>("seek", { seconds }),
  setLoop: (start: number | null, end: number | null) => invoke<void>("set_loop", { start, end }),
  updateTrack: (index: number, patch: TrackPatch) => invoke<void>("update_track", { index, patch }),
  updateMetronome: (patch: MetronomePatch) => invoke<void>("update_metronome", { patch }),
  editTempo: (edit: TempoEdit) => invoke<BeatAnalysis>("edit_tempo", { edit }),
  reanalyzeTempo: (mode: TempoMode) => invoke<BeatAnalysis>("reanalyze_tempo", { mode }),
  forgetTypedBpm: () => invoke<void>("forget_typed_bpm"),
  setMasterGain: (gainDb: number) => invoke<void>("set_master_gain", { gainDb }),
  updateSongBus: (gainDb: number | null, muted: boolean | null) =>
    invoke<void>("update_song_bus", { gainDb, muted }),
  listOutputDevices: () => invoke<DeviceView[]>("list_output_devices"),
  setOutputDevice: (id: string | null) => invoke<void>("set_output_device", { id }),
  listAudioInputs: () => invoke<InputDeviceView[]>("list_audio_inputs"),
  getInputs: () => invoke<InputView[]>("get_inputs"),
  addAudioInput: (deviceId: string) => invoke<InputView[]>("add_audio_input", { deviceId }),
  removeAudioInput: (index: number) => invoke<InputView[]>("remove_audio_input", { index }),
  updateAudioInput: (index: number, patch: InputPatch) => invoke<InputView[]>("update_audio_input", { index, patch }),
  getDrums: () => invoke<DrumState>("get_drums"),
  setMidiPort: (portId: string | null) => invoke<DrumState>("set_midi_port", { portId }),
  setDrumBrand: (brandId: string) => invoke<DrumState>("set_drum_brand", { brandId }),
  drumLearn: (pad: DrumPad | null) => invoke<DrumState>("drum_learn", { pad }),
  /** Returns the song time the music starts from, after the count-in. */
  startRecording: (video = false) => invoke<number>("start_recording", { video }),
  stopRecording: () => invoke<RecordingResult>("stop_recording"),
  updateTake: (id: string, patch: TrackPatch) => invoke<void>("update_take", { id, patch }),
  // Recording in the phone app; the result comes with `take-finished`.
  openMicrophone: () => invoke<Listening>("open_microphone"),
  closeMicrophone: () => invoke<void>("close_microphone"),
  chooseInput: (id: string) => invoke<Listening>("choose_input", { id }),
  chooseChannels: (firstChannel: number, stereo: boolean) => invoke<Listening>("choose_channels", { firstChannel, stereo }),
  openCamera: (front: boolean) => invoke<CameraView>("open_camera", { front }),
  closeCamera: () => invoke<void>("close_camera"),
  openFilm: (id: string) => invoke<OpenFilm>("open_film", { id }),
  filmStill: (id: string, edit: VideoEdit, at: number) => invoke<string>("film_still", { id, edit, at }),
  exportTakeVideo: (id: string, edit: VideoEdit) => invoke<string>("export_take_video", { id, edit }),
  cancelTakeVideo: () => invoke<void>("cancel_take_video"),
  watchExport: (path: string) => invoke<void>("watch_export", { path }),
  removeTakeFilm: (id: string) => invoke<TakeList>("remove_take_film", { id }),
  startTake: (film: boolean) => invoke<TakeStarted>("start_take", { film }),
  stopTake: () => invoke<void>("stop_take"),
  listTakes: () => invoke<TakeList>("list_takes"),
  useTake: (id: string) => invoke<SongView>("use_take", { id }),
  renameTake: (id: string, name: string) => invoke<void>("rename_take", { id, name }),
  shiftTake: (id: string, ms: number) => invoke<SongView>("shift_take", { id, ms }),
  removeTake: (id: string) => invoke<SongView>("remove_take", { id }),
  leftRecordings: () => invoke<LeftRecordings>("get_left_recordings"),
  saveLeftRecording: (id: string) => invoke<SavedTake | null>("save_left_recording", { id }),
  discardRecording: (id: string) => invoke<void>("discard_recording", { id }),
  resetMix: () => invoke<MixView>("reset_mix"),
  /** `takes`: the takes to balance (all when omitted). */
  autoBalance: (takes?: string[]) => invoke<BalanceResult>("auto_balance", { takes: takes ?? null }),
  levelTakes: () => invoke<LevelResult>("level_takes"),
  setStemFormat: (format: StemFormat) => invoke<void>("set_stem_format", { format }),
  getWavStems: () => invoke<WavStems>("get_wav_stems"),
  convertWavStems: () => invoke<void>("convert_wav_stems"),
  setAutoBalance: (enabled: boolean) => invoke<void>("set_auto_balance", { enabled }),
  setLyricsAuto: (enabled: boolean) => invoke<void>("set_lyrics_auto", { enabled }),
  matchTone: (take: string) => invoke<MixView>("match_tone", { take }),
  getLyrics: (online: boolean, refresh = false) => invoke<Lyrics | null>("get_lyrics", { online, refresh }),
  setLyrics: (text: string) => invoke<Lyrics | null>("set_lyrics", { text }),
  setLyricsOffset: (offsetSecs: number) => invoke<Lyrics | null>("set_lyrics_offset", { offsetSecs }),
  getChords: () => invoke<ChordChart>("get_chords"),
  setRecordOffset: (ms: number) => invoke<void>("set_record_offset", { ms }),
  /** An M4A only on a phone; `mixEncoder.ts` makes it on a computer. */
  exportMix: (includeClick: boolean, format: MixFormat) => invoke<string>("export_mix", { includeClick, format }),
  /** The mix as a WAV of `size` bytes, to be encoded. The file goes back with
   *  `videoSaveChunk` and `videoSaveEnd`, under the same handle. */
  mixSoundBegin: (includeClick: boolean) => invoke<{ handle: number; size: number }>("mix_sound_begin", { includeClick }),
  mixSoundRead: (handle: number, offset: number, len: number) => invoke<ArrayBuffer>("mix_sound_read", { handle, offset, len }),
  shareExport: (path: string) => invoke<void>("share_export", { path }),
  songLoudness: (id: string) => invoke<number[]>("song_loudness", { id }),
  revealExport: (path: string) => invoke<void>("reveal_export", { path }),
  listExports: () => invoke<ExportList>("list_exports"),
  openExport: (path: string) => invoke<void>("open_export", { path }),
  openExportDir: () => invoke<void>("open_export_dir"),
  checkForUpdate: () => invoke<UpdateInfo | null>("check_for_update"),
  skipUpdate: (version: string) => invoke<void>("skip_update", { version }),
  setUpdateCheck: (enabled: boolean) => invoke<void>("set_update_check", { enabled }),
  desktopEntryStatus: () => invoke<DesktopEntryStatus>("desktop_entry_status"),
  setDesktopEntry: (install: boolean) => invoke<DesktopEntryStatus>("set_desktop_entry", { install }),
  /** Silent before `songFrom` (where the music started after the count-in). */
  renderClipAudio: (startSecs: number, durationSecs: number, songFrom?: number) =>
    invoke<ArrayBuffer>("render_clip_audio", { startSecs, durationSecs, songFrom: songFrom ?? null }),
  videoSaveBegin: (tag: string, ext: string) => invoke<number>("video_save_begin", { tag, ext }),
  /** Appends `bytes`, or writes them at `position` (the muxer patches sizes). */
  videoSaveChunk: (handle: number, bytes: Uint8Array, position?: number) =>
    invoke<void>("video_save_chunk", bytes, {
      headers: { "x-handle": String(handle), ...(position === undefined ? {} : { "x-offset": String(position) }) },
    }),
  /** `markPriming`: the file comes from the frame-by-frame exporter. */
  videoSaveEnd: (handle: number, keep: boolean, markPriming = false) =>
    invoke<string | null>("video_save_end", { handle, keep, markPriming }),
  /** The camera recording goes to the open song's folder while filming
   *  (chunks through `videoSaveChunk`; `videoSaveEnd(handle, false)` drops it). */
  clipSaveBegin: (ext: string) => invoke<number>("clip_save_begin", { ext }),
  /** The recording is complete: it replaces the song's previous one. */
  clipSaveEnd: (handle: number, timing: ClipTiming) => invoke<void>("clip_save_end", { handle, timing }),
  clipLoad: (songId: string) => invoke<SavedClip | null>("clip_load", { songId }),
  /** Up to 16 MB of the saved recording. */
  clipRead: (songId: string, offset: number, len: number) => invoke<ArrayBuffer>("clip_read", { songId, offset, len }),
  clipMarkExported: (songId: string) => invoke<void>("clip_mark_exported", { songId }),
};

export const events = {
  onJob: (cb: (u: JobUpdate) => void): Promise<UnlistenFn> => listen<JobUpdate>("job-update", (e) => cb(e.payload)),
  onTransport: (cb: (t: TransportTick) => void): Promise<UnlistenFn> =>
    listen<TransportTick>("transport", (e) => cb(e.payload)),
  /** Phone app: the list went on to another song by itself. */
  onSongChanged: (cb: () => void): Promise<UnlistenFn> => listen<string>("song-changed", () => cb()),
  onLibraryChanged: (cb: () => void): Promise<UnlistenFn> => listen("library-changed", () => cb()),
  onConvertProgress: (cb: (p: { done: number; total: number }) => void): Promise<UnlistenFn> =>
    listen<{ done: number; total: number }>("convert-progress", (e) => cb(e.payload)),
  onLyricsReady: (cb: (songId: string) => void): Promise<UnlistenFn> => listen<string>("lyrics-ready", (e) => cb(e.payload)),
  onDevicesChanged: (cb: (c: DevicesChanged) => void): Promise<UnlistenFn> =>
    listen<DevicesChanged>("audio-devices-changed", (e) => cb(e.payload)),
  onTakeFinished: (cb: (f: TakeFinished) => void): Promise<UnlistenFn> =>
    listen<TakeFinished>("take-finished", (e) => cb(e.payload)),
  /** Phone app: the open microphone changed, or was closed, without the user. */
  onMicrophone: (cb: (now: Listening | null) => void): Promise<UnlistenFn> =>
    listen<Listening | null>("microphone", (e) => cb(e.payload)),
  /** Phone app: every channel of the open microphone, while nothing is recorded. */
  onChannelLevels: (cb: (levels: number[]) => void): Promise<UnlistenFn> =>
    listen<number[]>("channel-levels", (e) => cb(e.payload)),
  onInputLevels: (cb: (levels: number[]) => void): Promise<UnlistenFn> =>
    listen<number[]>("input-levels", (e) => cb(e.payload)),
  onDrumHit: (cb: (hit: DrumHit) => void): Promise<UnlistenFn> => listen<DrumHit>("drum-hit", (e) => cb(e.payload)),
  onDrumLearned: (cb: (pad: DrumPad, note: number) => void): Promise<UnlistenFn> =>
    listen<[DrumPad, number]>("drum-learned", (e) => cb(e.payload[0], e.payload[1])),
  onModelProgress: (cb: (p: number) => void): Promise<UnlistenFn> =>
    listen<number>("model-progress", (e) => cb(e.payload)),
  onExportProgress: (cb: (p: number) => void): Promise<UnlistenFn> =>
    listen<number>("export-progress", (e) => cb(e.payload)),
};
