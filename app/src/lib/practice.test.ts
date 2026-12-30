import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChordChart, ChordSpan, SongView } from "./types";

const setPractice = vi.fn((_speed: number, _key: number) => Promise.resolve());
vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({ isApiError: () => false, api: { setPractice }, events: {} }));

const { app } = await import("./app.svelte");
const { i18n } = await import("./i18n/index.svelte");
const { keyText, nextSpeed, practice, transposed } = await import("./practice.svelte");

const beat = (bpm: number, beats: number[]) =>
  ({ project: { analysis: { bpm, beats, beatsPerBar: 4, downbeatPhase: 0, confidence: 1 } } }) as unknown as SongView;

beforeEach(() => {
  i18n.locale = "en";
  setPractice.mockClear();
  app.song = beat(120, [0, 0.5, 1]);
  Object.assign(app.transport, { speed: 1, key: 0 });
});

describe("speed", () => {
  it("goes in fives, or in single percent, between half and one and a half", () => {
    expect([nextSpeed(100, -5), nextSpeed(73, -5), nextSpeed(73, 5), nextSpeed(100, 5)]).toEqual([95, 70, 75, 105]);
    expect([nextSpeed(73, -1), nextSpeed(73, 1), nextSpeed(50, -1), nextSpeed(52, -5), nextSpeed(148, 5)]).toEqual([72, 74, 50, 50, 150]);
  });
  it("tells the tempo that is heard", () => {
    practice.changeSpeed(-5);
    expect(setPractice).toHaveBeenLastCalledWith(0.95, 0);
    expect([practice.speedText, practice.tempoText, practice.text]).toEqual(["95%", "114 BPM", "95%"]);
    app.song = beat(0, []);
    expect(practice.tempoText).toBe("");
  });
});

describe("key", () => {
  it("moves by semitones, up to six", () => {
    for (let i = 0; i < 8; i++) practice.changeKey(-1);
    expect(setPractice).toHaveBeenLastCalledWith(1, -6);
    expect([keyText(-6), keyText(0), keyText(2), practice.text]).toEqual(["−6", "0", "+2", "key −6"]);
  });
  it("and speed go back with one press", () => {
    Object.assign(app.transport, { speed: 0.7, key: 3 });
    expect(practice.on).toBe(true);
    practice.reset();
    expect(setPractice).toHaveBeenLastCalledWith(1, 0);
    expect(practice.on).toBe(false);
  });
});

describe("chords", () => {
  const chord = (root: number, quality: ChordSpan["quality"], name: string): ChordSpan => ({ start: 0, end: 1, root, quality, name });
  const chart = (key: string, chords: ChordSpan[]): ChordChart => ({ version: 1, key, chords, bpm: 120, firstBeat: 0 });
  const read = (c: ChordChart) => [c.key, ...c.chords.map((x) => x.name)];

  it("are the ones that are heard, written as in their key", () => {
    const g = chart("G", [chord(7, "major", "G"), chord(4, "minor", "Em"), chord(0, "power", "C5")]);
    expect(read(transposed(g, 0))).toEqual(["G", "G", "Em", "C5"]);
    expect(read(transposed(g, 2))).toEqual(["A", "A", "F#m", "D5"]);
    expect(read(transposed(g, -4))).toEqual(["Eb", "Eb", "Cm", "Ab5"]);
    expect(read(transposed(chart("Bbm", [chord(10, "minor", "Bbm")]), -6))).toEqual(["Em", "Em"]);
    expect(read(transposed(chart("Em", [chord(4, "minor", "Em")]), 1))).toEqual(["Fm", "Fm"]);
    app.chords = g;
    app.transport.key = 2;
    expect(practice.chords?.key).toBe("A");
  });
});
