// The open song slower, faster or in another key, in the phone app. The
// backend has the values (practice.rs): a recording and another song put them
// back, and every transport tick tells.
import { api } from "./api";
import { app } from "./app.svelte";
import { formatBpm } from "./format";
import { i18n } from "./i18n/index.svelte";
import type { ChordChart, ChordSpan } from "./types";

/** In percent; 100 is the song's own speed. */
export const [SLOWEST, FASTEST] = [50, 150];
/** In semitones, either way. */
export const FARTHEST_KEY = 6;

/** `by` percent further; whole fives go to the next multiple of five. */
export function nextSpeed(percent: number, by: number): number {
  const next = Math.abs(by) < 5 ? percent + by : by > 0 ? Math.floor(percent / 5) * 5 + by : Math.ceil(percent / 5) * 5 + by;
  return Math.min(FASTEST, Math.max(SLOWEST, next));
}

export const keyText = (key: number) => `${key > 0 ? "+" : key < 0 ? "−" : ""}${Math.abs(key)}`;

const SHARP = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLAT = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
/** Major keys that are written with flats, as in the backend (chords.rs). */
const FLAT_KEYS = [5, 10, 3, 8, 1];
const ENDING = { major: "", minor: "m", power: "5" };

/** The chords that are heard with the song `by` semitones higher. */
export function transposed(chart: ChordChart, by: number): ChordChart {
  if (by === 0) return chart;
  const moved = (root: number) => (root + by + 12) % 12;
  const minor = chart.key.endsWith("m");
  const name = minor ? chart.key.slice(0, -1) : chart.key;
  const tonic = moved(Math.max(SHARP.indexOf(name), FLAT.indexOf(name)));
  const names = FLAT_KEYS.includes(minor ? (tonic + 3) % 12 : tonic) ? FLAT : SHARP;
  const chord = (c: ChordSpan): ChordSpan => {
    const root = moved(c.root);
    return { ...c, root, name: `${names[root]}${ENDING[c.quality]}` };
  };
  return { ...chart, key: `${names[tonic]}${minor ? "m" : ""}`, chords: chart.chords.map(chord) };
}

class Practice {
  readonly speed = $derived(app.transport.speed);
  readonly key = $derived(app.transport.key);
  /** The song is not as it was recorded. */
  readonly on = $derived(this.speed !== 1 || this.key !== 0);
  readonly percent = $derived(Math.round(this.speed * 100));
  /** The chords of the open song in the key that is heard. */
  readonly chords = $derived(app.chords && transposed(app.chords, this.key));

  /** "70 %", as the language writes it. */
  get speedText(): string {
    return new Intl.NumberFormat(i18n.locale, { style: "percent" }).format(this.percent / 100);
  }

  /** The tempo that is heard, or nothing for a song without a beat. */
  get tempoText(): string {
    const beat = app.song?.project.analysis;
    return beat && beat.beats.length > 1 && beat.bpm > 0 ? `${formatBpm(beat.bpm * this.speed)} BPM` : "";
  }

  /** What is different, in a few characters. */
  get text(): string {
    const parts = [this.speed === 1 ? "" : this.speedText, this.key === 0 ? "" : i18n.t("phone.speed.inKey", { n: keyText(this.key) })];
    return parts.filter(Boolean).join(" · ");
  }

  async set(percent: number, key: number): Promise<void> {
    Object.assign(app.transport, { speed: percent / 100, key }); // until the next tick
    await app.guard(() => api.setPractice(percent / 100, key));
  }

  changeSpeed(by: number): void {
    void this.set(nextSpeed(this.percent, by), this.key);
  }

  changeKey(by: 1 | -1): void {
    void this.set(this.percent, Math.min(FARTHEST_KEY, Math.max(-FARTHEST_KEY, this.key + by)));
  }

  reset(): void {
    void this.set(100, 0);
  }
}

export const practice = new Practice();
