// What a video of a filmed take will look like, before it is made: its
// shape, the texts on it and its part of the song. The film itself never
// changes.
import { api } from "./api";
import { app } from "./app.svelte";
import { takes } from "./phoneTakes.svelte";
import { takeVideo } from "./takeVideo.svelte";
import { barsOf } from "./timeline";
import type { OpenFilm, SongPart, TakeEntry, VideoChoices, VideoEdit } from "./types";
import { FORMATS } from "./video/formats";
import { type End, isWhole, moveEnd, stepEnd } from "./videoCut";

/** What is shown at the end of the part: its last pictures. */
const BEFORE_THE_END = 0.05;

class VideoEditor {
  private take = $state<TakeEntry | null>(null);
  private songId = $state<string>();
  private opened = $state<OpenFilm | null>(null);
  choices = $state<VideoChoices>({ format: "filmed", cover: false, title: false, artist: false, line: "" });
  focus = $state(0.5);
  part = $state<SongPart>({ from: 0, to: 0 });
  /** The ends go from bar to bar. */
  snapping = $state(true);
  /** Song time of the picture. */
  private at = $state(0);
  /** The picture as it will be in the video. */
  still = $state<string | null>(null);
  stillFailed = $state(false);
  private asking = false;
  /** What the last video was made of, while the editor is open. */
  private madeOf = $state<string | null>(null);

  /** The film of the open song. */
  get film(): OpenFilm | null {
    return this.songId === app.song?.project.id ? this.opened : null;
  }

  get bars(): number[] {
    return app.song ? barsOf(app.song.project.analysis).map((b) => b.time) : [];
  }

  private get goesTo(): number[] {
    return this.snapping ? this.bars : [];
  }

  get edit(): VideoEdit {
    const cut = !this.opened || isWhole(this.part, this.opened.part) ? null : { ...this.part };
    return { choices: { ...this.choices }, focus: this.focus, cut };
  }

  /** Something is drawn on the pictures or cut off them. Otherwise they are
   *  copied as they were filmed. */
  get drawn(): boolean {
    const { format, cover, title, artist, line } = this.choices;
    const texts = title || line.trim() !== "" || (cover && !!app.song?.cover) || (artist && !!app.song?.project.metadata?.artist);
    return format !== "filmed" || texts;
  }

  /** Which way a part of the picture is lost, if any is. */
  get cropped(): "sides" | "ends" | null {
    const format = FORMATS.find((f) => f.id === this.choices.format);
    if (!this.film || !format) return null;
    const difference = this.film.width / this.film.height - format.width / format.height;
    return Math.abs(difference) < 0.01 ? null : difference > 0 ? "sides" : "ends";
  }

  /** The finished video is the one that is shown. */
  get upToDate(): boolean {
    return takeVideo.ready !== null && this.madeOf === JSON.stringify(this.edit);
  }

  async open(take: TakeEntry): Promise<void> {
    if (takeVideo.making || app.exportProgress !== null || !(await takes.use(take))) return;
    const song = app.song?.project.id;
    const film = await app.guard(() => api.openFilm(take.id));
    if (!film || app.song?.project.id !== song) return;
    this.take = take;
    this.songId = song;
    this.opened = film;
    this.choices = film.choices;
    this.focus = 0.5;
    this.part = { ...film.part };
    this.snapping = this.bars.length > 0;
    this.madeOf = this.still = null;
    this.show("from");
  }

  close(): void {
    this.opened = this.take = this.still = null;
  }

  /** Shows the picture at one end of the part. */
  private show(end: End): void {
    this.at = end === "from" ? this.part.from : this.part.to - BEFORE_THE_END;
    void this.draw();
  }

  set(patch: Partial<VideoChoices>): void {
    if (patch.format && patch.format !== this.choices.format) this.focus = 0.5;
    this.choices = { ...this.choices, ...patch };
    void this.draw();
  }

  setFocus(focus: number): void {
    this.focus = focus;
    void this.draw();
  }

  move(end: End, secs: number): void {
    this.cut(moveEnd(this.part, end, secs, this.wholePart, this.goesTo), end);
  }

  step(end: End, by: 1 | -1): void {
    this.cut(stepEnd(this.part, end, by, this.wholePart, this.goesTo), end);
  }

  uncut(): void {
    this.cut({ ...this.wholePart }, "from");
  }

  private get wholePart(): SongPart {
    return this.opened?.part ?? this.part;
  }

  private cut(part: SongPart, end: End): void {
    this.part = part;
    this.show(end);
  }

  /** Asks for one picture at a time: while a finger moves, only the last
   *  place it was at matters. */
  private async draw(): Promise<void> {
    if (this.asking) return;
    this.asking = true;
    let shown = "";
    while (this.take && shown !== this.wanted) {
      shown = this.wanted;
      const [id, edit, at] = [this.take.id, this.edit, this.at];
      const still = await api.filmStill(id, edit, at).catch(() => null);
      this.stillFailed = still === null;
      if (still && this.take?.id === id) this.still = still;
    }
    this.asking = false;
  }

  private get wanted(): string {
    return JSON.stringify([this.take?.id, this.choices, this.focus, this.at]);
  }

  async make(): Promise<void> {
    if (!this.take) return;
    const { take, edit } = this;
    if (await takeVideo.make(take, edit)) this.madeOf = JSON.stringify(edit);
  }
}

export const videoEditor = new VideoEditor();
