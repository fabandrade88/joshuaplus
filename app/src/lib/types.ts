// Mirrors of the Rust IPC types (serde camelCase).
import type { FormatId } from "./video/formats";

export type StemKind = "vocals" | "drums" | "bass" | "guitar" | "acoustic" | "piano" | "other";
export type SeparatorChoice = "studio" | "quick" | "cloud";
export type ImportStage = "downloadingModel" | "validating" | "decoding" | "analyzingTempo" | "separating" | "finalizing";
export type JobStatus = "queued" | "running" | "done" | "failed" | "cancelled";

export interface ApiError {
  code: string;
  message: string;
}

export interface AppInfo {
  version: string;
  locale: string | null;
  workspace: string | null;
  inbox: string | null;
  separator: SeparatorChoice;
  modelInstalled: boolean;
  modelSizeMb: number;
  cloudConfigured: boolean;
  audio: { device: string; sampleRate: number; channels: number } | null;
  audioError: string | null;
  outputDevice: string | null;
  exportDir: string | null;
  exportDirCustom: boolean;
  suggestedWorkspace: string | null;
  musicDir: string | null;
  /** Tell the user about new releases. */
  updateCheck: boolean;
  autoBalance: boolean;
  /** How the instruments of new separations are stored. */
  stemFormat: StemFormat;
  lyricsAuto: boolean;
  /** Running as the phone app. */
  phone: boolean;
  /** How much may be kept; `null` is without a limit. */
  limits: { separatedSongs: number | null; lists: number | null; takes: number };
  /** No other app sees the library: exports are deleted after a day. */
  privateLibrary: boolean;
}

/** A newer published release. */
export interface UpdateInfo {
  version: string;
  url: string;
}

/** An audio interface was plugged in or out (see the device watchdog). */
export interface DevicesChanged {
  lostOutput: string | null;
  output: string | null;
  restored: boolean;
  inputsChanged: boolean;
}

/** Linux AppImage application-menu entry. */
export interface DesktopEntryStatus {
  available: boolean;
  installed: boolean;
  asked: boolean;
}

export interface ExportFile {
  name: string;
  path: string;
  kind: "audio" | "video";
  size: number;
  modifiedUnix: number;
}

export interface ExportList {
  dir: string;
  files: ExportFile[];
}

export interface SongSummary {
  id: string;
  title: string;
  bpm: number;
  durationSecs: number;
  separator: string;
  stems: number;
  createdUnix: number;
  folder: string | null;
  artist?: string | null;
  hasCover?: boolean;
  /** Thumbnail as a data: URL. */
  cover?: string | null;
  /** Space the separated instruments take (phone app). */
  stemsBytes?: number;
}

export interface SongMetadata {
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  albumArtist?: string | null;
  year?: string | null;
  genre?: string | null;
  track?: string | null;
  composer?: string | null;
  label?: string | null;
}

export type FolderColor = "amber" | "rose" | "violet" | "green" | "cyan" | "slate";

export interface Folder {
  id: string;
  name: string;
  color: FolderColor;
  createdUnix: number;
  order: string[];
}

export interface TrackSettings {
  stem: StemKind;
  file: string;
  gainDb: number;
  pan: number;
  muted: boolean;
  solo: boolean;
}

/** A recorded take (one input), aligned to the song. */
export interface TakeSettings {
  id: string;
  name: string;
  file: string;
  offsetSecs: number;
  createdUnix: number;
  gainDb: number;
  pan: number;
  muted: boolean;
  solo: boolean;
  /** Room send 0..1: puts the take in the same space as the band. */
  room: number;
  /** How much of the tone match is heard, 0..1 (0 = as recorded). */
  tone?: number;
  /** Tone-match equaliser, dB per octave band (31 Hz…16 kHz); absent if none. */
  toneEq?: number[];
  /** Extra low end for kick and toms, 0..1. */
  body?: number;
}

/** A take in the list of a song: heard with it, or kept. */
export interface TakeEntry extends TakeSettings {
  active: boolean;
  /** Moved by the user, in milliseconds (positive: earlier). */
  shiftMs: number;
  lengthSecs: number;
  bytes: number;
  /** Size of the film that was made with it. */
  filmBytes: number | null;
}

export interface TakeList {
  takes: TakeEntry[];
  /** How many of `limits.takes` they are. */
  recordings: number;
  /** How far new takes are moved, in milliseconds. */
  newShiftMs: number;
  /** What was recorded from last. */
  input: PhoneInput | null;
}

/** Something the phone can record from. */
export interface AudioInput {
  id: string;
  name: string;
  active: boolean;
}

/** What the phone's open microphone hears. */
export interface Listening {
  /** Everything that is connected; the active one is open. */
  inputs: AudioInput[];
  /** Channels of the active input, and the ones that are recorded. */
  channels: number;
  firstChannel: number;
  stereo: boolean;
  /** The microphone sounds like a phone call. */
  lowQuality: boolean;
  /** The input the user wanted, if the system stayed with the active one. */
  refused: string | null;
}

/** An input that was recorded from. */
export interface PhoneInput {
  id: string;
  name: string;
  channels: number;
  firstChannel: number;
  stereo: boolean;
}

export interface TakeStarted {
  fromSecs: number;
  microphone: Listening;
}

/** A recording that became a take. */
export interface SavedTake {
  id: string;
  name: string;
  songId: string;
  /** Of the song. */
  title: string;
  saturatedDb: number | null;
  /** It was filmed. */
  film: boolean;
}

/** The phone's camera that is open. */
export interface CameraView {
  front: boolean;
  canFlip: boolean;
}

/** What a video of a take looks like; the next one begins with it again. */
export interface VideoChoices {
  /** `filmed`: as the phone was held. */
  format: "filmed" | FormatId;
  cover: boolean;
  title: boolean;
  artist: boolean;
  /** A line of the user's own; empty for none. */
  line: string;
}

/** A part of the song, in seconds. */
export interface SongPart {
  from: number;
  to: number;
}

export interface VideoEdit {
  choices: VideoChoices;
  /** What stays of a picture that is too wide or too high: 0 is its left or
   *  top end, 1 the other one. */
  focus: number;
  /** `null` for everything that was filmed. */
  cut: SongPart | null;
}

export interface OpenFilm {
  width: number;
  height: number;
  /** What was filmed. */
  part: SongPart;
  /** How loud the take is over that part (0..255). */
  outline: number[];
  choices: VideoChoices;
}

/** A phone recording is over, whoever ended it. */
export interface TakeFinished {
  ending: "stopped" | "songEnded" | "interrupted" | "inputChanged" | "diskFull";
  /** `null` if the song never started, or with an `error`. */
  take: SavedTake | null;
  error: ApiError | null;
  overflowed: boolean;
  /** The song stopped for a moment while recording: a part is out of time. */
  waited: boolean;
  /** It was filmed, and the film could not be kept. */
  filmLost: boolean;
  song: SongView | null;
}

/** A recording that is not a take yet: the app was closed, or it could not
 *  be saved. */
export interface LeftRecording {
  id: string;
  songId: string | null;
  /** `null` if its song is gone. */
  title: string | null;
  createdUnix: number;
  lengthSecs: number;
  bytes: number;
}

export interface LeftRecordings {
  recovered: SavedTake[];
  unsaved: LeftRecording[];
}

export interface LyricLine {
  secs: number;
  text: string;
}

/** Stored next to the song (`lyrics.json`). */
export interface Lyrics {
  /** `lrclib` or `user` (pasted). */
  source: string;
  synced: LyricLine[];
  plain: string;
  instrumental: boolean;
  offsetSecs: number;
}

export interface ChordSpan {
  start: number;
  end: number;
  root: number;
  quality: "major" | "minor" | "power";
  name: string;
}

export interface ChordChart {
  version: number;
  key: string;
  chords: ChordSpan[];
  bpm: number;
  firstBeat: number;
}

export interface BeatAnalysis {
  bpm: number;
  beats: number[];
  beatsPerBar: number;
  downbeatPhase: number;
  confidence: number;
  variableTempo?: boolean;
}

export interface SongProject {
  schemaVersion: number;
  id: string;
  title: string;
  sourceFile: string;
  sampleRate: number;
  durationSecs: number;
  separator: string;
  createdUnix: number;
  analysis: BeatAnalysis;
  tracks: TrackSettings[];
  metronome: { gainDb: number; muted: boolean; countIn: boolean; countInBars: number; sound: ClickSound };
  masterGainDb: number;
  songGainDb: number;
  songMuted: boolean;
  metadata?: SongMetadata;
  hasCover?: boolean;
  titleEdited?: boolean;
  folder?: string | null;
  takes?: TakeSettings[];
  /** The tempo the user last typed (kept when the tempo is detected again). */
  typedBpm?: number | null;
}

export interface SongView {
  project: SongProject;
  peaks: number[][];
  audioReady: boolean;
  cover?: string | null;
}

export interface JobUpdate {
  id: number;
  /** A file (or a song in one of the user's folders) becomes a song of the
   *  library, or a song's instruments are separated. */
  kind: "import" | "folderImport" | "separation";
  /** The imported file, or the title of the song being separated. */
  fileName: string;
  status: JobStatus;
  stage: ImportStage | null;
  progress: number;
  error: ApiError | null;
  /** The song being separated; for an import, known once it is done. */
  songId: string | null;
  folder: string | null;
  /** What the job cost, once it is done. */
  report: JobReport | null;
}

/** A song in a folder that the user let the phone app read. */
export interface CatalogSong {
  /** Names the song in a command; not for display. */
  path: string;
  title: string;
  /** Folders between the chosen folder and the song. */
  within: string | null;
  /** Zero if not known. */
  bytes: number;
  /** The song of the library that this file became. */
  songId: string | null;
  /** The library has an earlier version of this file. */
  changed: boolean;
}

export interface CatalogFolder {
  id: string;
  name: string;
  songs: CatalogSong[];
}

/** What reading a folder found. */
export interface CatalogScan {
  folder: string;
  name: string;
  added: number;
  changed: number;
  removed: number;
}

/** 16-bit FLAC or 24-bit WAV. */
export type StemFormat = "flac" | "wav";

/** The file of "Export audio": everything, or small (AAC). */
export type MixFormat = "wav" | "m4a";

/** Instruments stored as WAV, which can be converted to FLAC. */
export interface WavStems {
  songs: number;
  bytes: number;
}

/** Time and memory one job took. */
export interface JobReport {
  songSecs: number;
  separatingSecs: number;
  totalSecs: number;
  /** Most memory the app has held since it started. */
  peakMemoryMb: number | null;
}

export interface TransportTick {
  positionSecs: number;
  /** Seconds of the song that pass in one second. */
  speed: number;
  /** Semitones above the song's own key. */
  key: number;
  playing: boolean;
  countingIn: boolean;
  meters: number[];
  master: [number, number];
  songMeter: number;
  ended: boolean;
  deviceError: boolean;
  /** Takes are being recorded. */
  recording?: boolean;
}

/** The open song's mixer levels after a whole-mix change. */
export interface MixView {
  tracks: TrackSettings[];
  takes: TakeSettings[];
  songGainDb: number;
  songMuted: boolean;
  masterGainDb: number;
}

export interface BalancedTake {
  id: string;
  /** The original instrument it replaces (now muted), if one matched. */
  stem: StemKind | null;
  gainDb: number;
}

export interface BalanceResult {
  mix: MixView;
  takes: BalancedTake[];
}

/** Takes set as loud as the song. */
export interface LevelResult {
  mix: MixView;
  /** How far the song went down to make room (dB); `null` if no take has anything to hear. */
  songDownDb: number | null;
}

/** When a camera recording and the song meet (video studio). */
export interface ClipTiming {
  durationSecs: number;
  /** Song time at video time 0. */
  songAtStart: number;
  /** Song time the music started from, after the count-in. */
  songFrom: number;
}

/** A song's camera recording kept on disk until it is filmed again. */
export interface SavedClip extends ClipTiming {
  ext: "mp4" | "webm";
  size: number;
  /** Exported at least once since it was filmed. */
  exported: boolean;
}

export interface RecordingResult {
  song: SongView;
  added: number;
  overflowed: boolean;
  /** An input arrived overdriven: the level (dBFS) its hits were squashed at. */
  saturatedDb: number | null;
  /** The takes start as loud as the song, which went down this far (dB) to
   *  make room. `null` if their level was left alone. */
  songDownDb: number | null;
}

export type RecordMode = "audio" | "video";

export interface DeviceView {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface TrackPatch {
  gainDb?: number;
  pan?: number;
  muted?: boolean;
  solo?: boolean;
  room?: number;
  tone?: number;
  body?: number;
}

export type ClickSound = "classic" | "woodblock" | "beep" | "cowbell" | "sticks" | "drums";

export interface MetronomePatch {
  gainDb?: number;
  muted?: boolean;
  countIn?: boolean;
  countInBars?: number;
  sound?: ClickSound;
}

export type TempoEdit =
  | { kind: "double" }
  | { kind: "half" }
  | { kind: "nudge"; value: number }
  | { kind: "downbeatAt"; value: number }
  | { kind: "beatsPerBar"; value: number }
  | { kind: "tap"; value: number[] }
  | { kind: "setBpm"; value: { bpm: number; anchor: number } };

export type TempoMode = "auto" | "constant" | "variable";

// ── Live inputs ─────────────────────────────────────────────────────────────

export interface InputDeviceView {
  id: string;
  name: string;
  channels: number;
  sampleRate: number;
  isDefault: boolean;
}

export interface InputView {
  index: number;
  deviceId: string;
  name: string;
  channels: number;
  sampleRate: number;
  firstChannel: number;
  stereo: boolean;
  monitor: boolean;
  gainDb: number;
  monitorOk: boolean;
  /** Same interface as the output: it monitors itself; the app won't play it again. */
  directMonitor: boolean;
  /** Armed: the next take records this input. */
  armed: boolean;
  canRecord: boolean;
  error: string | null;
}

export interface InputPatch {
  firstChannel?: number;
  stereo?: boolean;
  monitor?: boolean;
  gainDb?: number;
  armed?: boolean;
}

export type DrumPad =
  | "kick"
  | "snare"
  | "snareRim"
  | "snareCrossStick"
  | "hiHatClosed"
  | "hiHatOpen"
  | "hiHatPedal"
  | "tom1"
  | "tom2"
  | "tom3"
  | "tom4"
  | "crash1"
  | "crash2"
  | "ride"
  | "rideBell"
  | "splash"
  | "china"
  | "aux";

export interface KitBrand {
  id: string;
  name: string;
  models: string;
  preset: string;
  usbAudio: boolean;
}

export interface MidiPortInfo {
  id: string;
  name: string;
}

export interface DrumState {
  ports: MidiPortInfo[];
  portId: string | null;
  connected: string | null;
  error: string | null;
  brand: string;
  brands: KitBrand[];
  map: { notes: Record<string, DrumPad> };
  learning: DrumPad | null;
}

export type DrumHit =
  | { type: "strike"; pad: DrumPad | null; note: number; velocity: number }
  | { type: "hiHatPedal"; openness: number }
  | { type: "choke"; pad: DrumPad | null; note: number };
