// Recording and takes in the phone app: the one that is heard with the song
// and the earlier ones. The microphone, saving and recovery are the backend's
// (takes.rs); a recording always ends with its `take-finished` event, whoever
// ended it.
import { confirm } from "@tauri-apps/plugin-dialog";
import { api, events, isApiError } from "./api";
import { app } from "./app.svelte";
import { camera } from "./camera.svelte";
import { i18n } from "./i18n/index.svelte";
import { lists } from "./lists.svelte";
import { inputText, microphone, microphoneProblem } from "./microphone.svelte";
import { practice } from "./practice.svelte";
import type { LeftRecording, Listening, PhoneInput, SavedTake, SongView, TakeEntry, TakeFinished } from "./types";

/** Farthest a take can be moved, and by how much a press of a button does. */
export const MAX_SHIFT_MS = 300;
export const SHIFT_STEP_MS = 5;
/** The song is loaded again for every move, so wait for the last press. */
const SHIFT_AFTER_MS = 500;
/** If the result of a recording never arrives, the screen must not wait. */
const RESULT_WITHIN_MS = 4000;

class PhoneTakes {
  phase = $state<"idle" | "starting" | "recording" | "saving">("idle");
  /** Song time the recording started from. */
  private from = $state(0);
  /** What is being recorded. */
  source = $state<{ text: string; lowQuality: boolean } | null>(null);
  /** What was recorded from last. */
  lastInput = $state<PhoneInput | null>(null);
  /** What the user has to read, until they close it. */
  notice = $state<string | null>(null);
  /** Takes of the open song, the newest first. */
  list = $state<TakeEntry[]>([]);
  private listedSong: string | undefined;
  newShiftMs = $state(0);
  /** A take is being changed: the song loads again. */
  changing = $state(false);
  /** Saved after the app was closed in the middle of a recording. */
  recovered = $state<SavedTake[]>([]);
  /** The take that was filmed last, until its video is made. */
  filmed = $state<SavedTake | null>(null);
  /** Recordings that are not in a song yet. */
  unsaved = $state<LeftRecording[]>([]);
  private shiftTimer: ReturnType<typeof setTimeout> | undefined;
  private resultTimer: ReturnType<typeof setTimeout> | undefined;

  get active(): TakeEntry | undefined {
    return this.list.find((t) => t.active);
  }

  /** Recordings that would go away with a song. */
  countOf(songId: string): number {
    const listed = this.listedSong === songId ? this.list.length : 0;
    return listed + this.unsaved.filter((r) => r.songId === songId).length;
  }

  /** How many a song keeps. */
  get most(): number {
    return app.info?.limits.takes ?? 0;
  }

  get canRecord(): boolean {
    return this.phase === "idle" && !this.changing && app.canPlay && app.loadingId === null;
  }

  get elapsedSecs(): number {
    return Math.max(0, app.transport.positionSecs - this.from);
  }

  /** Call it once, when the phone app starts. */
  async init(): Promise<void> {
    await events.onTakeFinished((f) => this.onFinished(f));
    await microphone.init();
    // The system may have reloaded this page in the middle of a recording.
    await api.stopTake().catch(() => undefined);
    await camera.init();
    await this.refreshLeft();
  }

  /** Records, and films too if the camera is open. */
  async start(film = false): Promise<void> {
    if (!this.canRecord) return;
    this.notice = null;
    this.phase = "starting";
    app.songHeld = true;
    app.forgetLoop(); // a take is one straight pass through the song
    if (practice.on) app.notify(i18n.t("phone.speed.recordings"));
    try {
      const started = await api.startTake(film);
      this.from = started.fromSecs;
      this.showSource(started.microphone);
      if (this.phase === "starting") this.phase = "recording";
    } catch (e) {
      this.release();
      const full = isApiError(e) && e.code === "take_limit";
      this.notice = full ? i18n.t("phone.takes.full", { n: this.most }) : microphoneProblem(e);
    }
  }

  private showSource(heard: Listening): void {
    const name = heard.inputs.find((i) => i.active)?.name;
    this.source = { text: name ? inputText({ ...heard, name }) : "", lowQuality: heard.lowQuality };
  }

  async stop(): Promise<void> {
    if (this.phase !== "recording") return;
    this.phase = "saving";
    await app.guard(() => api.stopTake());
    if (this.phase !== "saving") return;
    this.resultTimer = setTimeout(() => {
      this.release();
      void app.reopenSong(false);
      void this.refreshLeft();
    }, RESULT_WITHIN_MS);
  }

  private release(): void {
    clearTimeout(this.resultTimer);
    this.phase = "idle";
    app.songHeld = false;
  }

  private onFinished(f: TakeFinished): void {
    this.release();
    void camera.hide();
    if (f.take?.film) this.filmed = f.take;
    if (f.song) this.showSong(f.song);
    const name = f.take?.name ?? "";
    if (f.error) this.notice = i18n.t("phone.record.unsaved");
    else if (!f.take) app.notify(i18n.t("phone.record.nothing"));
    else if (f.ending === "interrupted" || f.ending === "inputChanged" || f.ending === "diskFull")
      this.notice = i18n.t(`phone.record.${f.ending}`, { name });
    else if (f.overflowed) this.notice = i18n.t("phone.record.overflow", { name });
    else if (f.filmLost) this.notice = i18n.t("phone.record.filmLost", { name });
    else if (f.waited) this.notice = i18n.t("phone.record.waited", { name });
    else if (f.take.saturatedDb !== null) this.notice = i18n.t("phone.record.saturated", { name });
    else app.notify(i18n.t("phone.record.saved", { name }));
    void this.refresh();
    void this.refreshLeft();
    void app.refreshLibrary();
  }

  /** The backend loaded the open song again. */
  private showSong(view: SongView): void {
    if (app.song?.project.id !== view.project.id) return;
    app.instrumentsReady = false;
    app.forgetLoop();
    app.applySongView(view);
  }

  // ── The takes of the open song ─────────────────────────────────────────
  async refresh(): Promise<void> {
    const song = app.song?.project.id;
    if (song !== this.listedSong) this.list = [];
    this.listedSong = song;
    const view = song ? await app.guard(() => api.listTakes()) : undefined;
    if (app.song?.project.id !== song) return; // another song was opened
    this.list = view?.takes ?? [];
    this.newShiftMs = view?.newShiftMs ?? 0;
    this.lastInput = view?.input ?? null;
  }

  private async change(work: () => Promise<SongView>): Promise<boolean> {
    if (this.changing || this.phase !== "idle") return false;
    clearTimeout(this.shiftTimer);
    this.changing = true;
    const view = await app.guard(work);
    this.changing = false;
    if (view) this.showSong(view);
    await this.refresh();
    return view !== undefined;
  }

  async use(take: TakeEntry): Promise<boolean> {
    return take.active || (await this.change(() => api.useTake(take.id)));
  }

  /** Plays the song with this take, from where the take starts. */
  async listen(take: TakeEntry): Promise<void> {
    if (!(await this.use(take))) return;
    await app.seek(take.offsetSecs - take.shiftMs / 1000);
    if (!app.transport.playing && !app.transport.countingIn) await app.togglePlay();
  }

  async rename(take: TakeEntry, name: string): Promise<void> {
    const wanted = name.trim();
    if (!wanted || wanted === take.name) return;
    await app.guard(() => api.renameTake(take.id, wanted));
    await this.refresh();
    const heard = app.song?.project.takes?.find((t) => t.id === take.id);
    const saved = this.list.find((t) => t.id === take.id);
    if (heard && saved) heard.name = saved.name;
  }

  async remove(take: TakeEntry): Promise<void> {
    const sure = await confirm(i18n.t(take.filmBytes === null ? "phone.takes.deleteConfirm" : "phone.takes.deleteFilmedConfirm", { name: take.name }), {
      kind: "warning",
      okLabel: i18n.t("phone.takes.delete"),
      cancelLabel: i18n.t("common.cancel"),
    });
    if (sure && (await this.change(() => api.removeTake(take.id)))) void app.refreshLibrary();
  }

  /** Moves the take that is heard, in milliseconds (positive: earlier). */
  shift(take: TakeEntry, ms: number): void {
    take.shiftMs = Math.min(MAX_SHIFT_MS, Math.max(-MAX_SHIFT_MS, Math.round(ms)));
    clearTimeout(this.shiftTimer);
    this.shiftTimer = setTimeout(() => void this.change(() => api.shiftTake(take.id, take.shiftMs)), SHIFT_AFTER_MS);
  }

  /** Recordings from now on start with this timing. */
  async keepShift(ms: number): Promise<void> {
    await app.guard(async () => {
      await api.setRecordOffset(ms);
      this.newShiftMs = ms;
    });
  }

  // ── Recordings that are not in a song yet ──────────────────────────────
  async refreshLeft(): Promise<void> {
    const left = await app.guard(() => api.leftRecordings());
    if (!left) return;
    this.recovered = [...this.recovered, ...left.recovered];
    this.unsaved = left.unsaved;
    if (left.recovered.length > 0) void app.refreshLibrary();
  }

  async openRecovered(take: SavedTake): Promise<void> {
    this.dismissRecovered(take);
    await lists.open(take.songId);
  }

  dismissRecovered(take: SavedTake): void {
    this.recovered = this.recovered.filter((t) => t.id !== take.id || t.songId !== take.songId);
  }

  async retry(left: LeftRecording): Promise<void> {
    if (this.changing) return;
    this.changing = true;
    try {
      const take = await api.saveLeftRecording(left.id);
      if (take && app.song?.project.id === take.songId) await app.reopenSong(false);
      else if (take) this.recovered = [...this.recovered, take];
    } catch {
      app.notify(i18n.t("phone.record.retryFailed"), 8000);
    }
    this.changing = false;
    await Promise.all([this.refresh(), this.refreshLeft()]);
  }

  async discard(left: LeftRecording): Promise<void> {
    const sure = await confirm(i18n.t("phone.record.discardConfirm"), {
      kind: "warning",
      okLabel: i18n.t("phone.takes.delete"),
      cancelLabel: i18n.t("common.cancel"),
    });
    if (!sure) return;
    await app.guard(() => api.discardRecording(left.id));
    await this.refreshLeft();
  }
}

export const takes = new PhoneTakes();
