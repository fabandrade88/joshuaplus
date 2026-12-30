import { describe, expect, it } from "vitest";
import { barCells, barRows, columnsFor, energyBetween, followScroll, inLoop, loopSpan, playingCell } from "./barMap";
import type { BeatAnalysis } from "./types";

/** Beats from `first` on, two per second. */
const song = (first: number, count: number, beatsPerBar = 4, downbeatPhase = 0): BeatAnalysis => ({
  bpm: 120, beats: Array.from({ length: count }, (_, i) => first + i / 2), beatsPerBar, downbeatPhase, confidence: 1,
});
const short = (cells: ReturnType<typeof barCells>) => cells.map((c) => [c.kind, c.number, c.start, c.end]);

describe("barCells", () => {
  it("makes a bar of every downbeat", () => {
    const cells = barCells(song(0, 12), 6);
    expect(short(cells)).toEqual([["bar", 1, 0, 2], ["bar", 2, 2, 4], ["bar", 3, 4, 6]]);
    expect(cells[1]!.beats).toEqual([[2, 2.5], [2.5, 3], [3, 3.5], [3.5, 4]]);
  });

  it("calls what comes before bar 1 the intro, upbeats included", () => {
    expect(short(barCells(song(1, 10, 4, 2), 6)).slice(0, 2)).toEqual([["intro", 0, 0, 2], ["bar", 1, 2, 4]]);
    expect(barCells(song(0.2, 8), 5)[0]!.kind).toBe("bar");
  });

  it("knows bars of any length", () => {
    expect(short(barCells(song(0, 14, 7), 7))).toEqual([["bar", 1, 0, 3.5], ["bar", 2, 3.5, 7]]);
    expect(barCells(song(0, 10, 5), 5).map((c) => c.beats.length)).toEqual([5, 5]);
  });

  it("does not let the last bar go beyond the song", () => {
    expect(short(barCells(song(0, 10), 5.2)).at(-1)).toEqual(["bar", 3, 4, 5.2]);
  });

  it("divides a song without a beat by time", () => {
    expect(short(barCells(song(0, 0), 5))).toEqual([["time", 1, 0, 2], ["time", 2, 2, 4], ["time", 3, 4, 5]]);
    expect(barCells(song(0, 0), 0)).toEqual([]);
  });
});

describe("energyBetween", () => {
  it("is the mean of the slices in between", () => {
    const energy = [0, 10, 20, 30];
    expect(energyBetween(energy, 4, 1, 3)).toBe(15);
    expect(energyBetween(energy, 4, 1.2, 1.3)).toBe(10);
    expect(energyBetween([], 4, 0, 1)).toBe(0);
    expect(energyBetween(energy, 0, 0, 1)).toBe(0);
  });
});

describe("the part that repeats", () => {
  const cells = barCells(song(1, 16), 9); // the intro and four bars
  it("covers whole cells", () => {
    expect(loopSpan(cells, { start: 3, end: 7 })).toEqual({ a: 2, b: 3 });
    expect(cells.map((c) => inLoop(c, { start: 3, end: 7 }))).toEqual([false, false, true, true, false]);
    expect(loopSpan(cells, { start: 0, end: 3 })).toEqual({ a: 0, b: 1 });
  });
  it("may cover none", () => {
    expect(loopSpan(cells, null)).toBeNull();
    expect(loopSpan(cells, { start: 3.4, end: 4 })).toBeNull();
  });
});

describe("on the phone", () => {
  it("knows what plays", () => {
    const cells = barCells(song(1, 8), 9);
    expect([0, 1, 4.9, 5, -1].map((t) => playingCell(cells, t))).toEqual([0, 1, 2, -1, -1]);
  });

  it("starts a row with bar 1", () => {
    expect(barRows(barCells(song(1, 24), 13), 4)).toEqual([[0], [1, 2, 3, 4], [5, 6]]);
    expect(barRows(barCells(song(0, 20), 10), 4)).toEqual([[0, 1, 2, 3], [4]]);
    expect(barRows([], 4)).toEqual([]);
  });

  it("fits as many bars as can be read", () => {
    // 320 and 440 px with normal text, a tablet, and the largest text.
    expect([288 / 17, 408 / 17, 608 / 17, 343 / 40].map(columnsFor)).toEqual([4, 4, 8, 2]);
  });

  it("scrolls when the next row is not to be seen", () => {
    expect(followScroll(2, 60, 0, 300)).toBeNull();
    expect(followScroll(3, 60, 0, 300)).toBeNull();
    expect(followScroll(4, 60, 0, 300)).toBe(180);
    expect(followScroll(0, 60, 500, 300)).toBe(0);
    expect(followScroll(20, 60, 0, 300)).toBe(1140);
    // Where it scrolls to, it stays.
    for (let row = 0; row < 40; row++) expect(followScroll(row, 60, followScroll(row, 60, 9999, 300)!, 300)).toBeNull();
  });
});
