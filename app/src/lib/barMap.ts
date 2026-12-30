// The song as a chart of bars: which bars there are, how loud they are and
// which of them repeat. Both apps draw it, each in its own way.
import type { BeatAnalysis } from "./types";

export interface BarCell {
  /** What comes before bar 1 is the intro. A song without a beat is divided
   *  by time instead of bars. */
  kind: "intro" | "bar" | "time";
  /** Bar (or part) number from 1; 0 for the intro. */
  number: number;
  start: number;
  end: number;
  /** Beginning and end of each beat. */
  beats: [number, number][];
}

/** Length of the parts of a song without a beat. */
const PART_SECS = 2;
/** A shorter pause before bar 1 is no intro. */
const MIN_INTRO_SECS = 0.3;

export function barCells(a: BeatAnalysis, duration: number): BarCell[] {
  const bpb = Math.max(1, a.beatsPerBar);
  const cells: BarCell[] = [];
  const downbeats = a.beats.map((_, i) => i).filter((i) => i % bpb === a.downbeatPhase % bpb);
  if (downbeats.length === 0) {
    for (let t = 0, k = 1; t < duration; t += PART_SECS, k++) {
      cells.push({ kind: "time", number: k, start: t, end: Math.min(duration, t + PART_SECS), beats: [[t, t + PART_SECS]] });
    }
    return cells;
  }
  const first = a.beats[downbeats[0] ?? 0] ?? 0;
  if (first > MIN_INTRO_SECS) cells.push({ kind: "intro", number: 0, start: 0, end: first, beats: [[0, first]] });
  downbeats.forEach((beat, k) => {
    const start = a.beats[beat] ?? 0;
    const period = (a.beats[beat + 1] ?? start + 60 / a.bpm) - start;
    const end = a.beats[downbeats[k + 1] ?? -1] ?? Math.min(duration, start + period * bpb);
    const beats = Array.from({ length: bpb }, (_, j): [number, number] => {
      const from = a.beats[beat + j] ?? start + j * period;
      return [from, a.beats[beat + j + 1] ?? from + period];
    });
    cells.push({ kind: "bar", number: k + 1, start, end, beats });
  });
  return cells;
}

/** Mean of `energy`, equal slices of the whole song, from `a` to `b` seconds. */
export function energyBetween(energy: readonly number[], duration: number, a: number, b: number): number {
  const n = energy.length;
  if (n === 0 || duration <= 0) return 0;
  const i0 = Math.max(0, Math.floor((a / duration) * n));
  const i1 = Math.min(n, Math.max(i0 + 1, Math.ceil((b / duration) * n)));
  let sum = 0;
  for (let i = i0; i < i1; i++) sum += energy[i] ?? 0;
  return sum / (i1 - i0);
}

interface Span {
  start: number;
  end: number;
}

/** The cell that plays at `secs`, or -1. */
export function playingCell(cells: readonly Span[], secs: number): number {
  return cells.findIndex((c) => secs >= c.start && secs < c.end);
}

/** Whether the part of the song that repeats covers the cell. */
export function inLoop(cell: Span, loop: Span | null): boolean {
  return !!loop && cell.start >= loop.start - 0.01 && cell.end <= loop.end + 0.01;
}

/** First and last cell of the part that repeats; null if it covers none. */
export function loopSpan(cells: readonly Span[], loop: Span | null): { a: number; b: number } | null {
  if (!loop) return null;
  const a = cells.findIndex((c) => c.start >= loop.start - 0.01);
  const b = cells.findLastIndex((c) => c.end <= loop.end + 0.01);
  return a >= 0 && b >= a ? { a, b } : null;
}

/** Bars per row for a chart this many times as wide as a letter is high:
 *  phrases mostly have four bars, so they stay below each other. */
export function columnsFor(width: number): number {
  if (width < 14) return 2;
  return width < 32 ? 4 : 8;
}

/** The cells in rows, by their index. The intro has a row of its own, so that
 *  bar 1 starts one. */
export function barRows(cells: readonly BarCell[], columns: number): number[][] {
  const rows: number[][] = cells[0]?.kind === "intro" ? [[0]] : [];
  for (let i = rows.length; i < cells.length; i += columns) {
    rows.push(Array.from({ length: Math.min(columns, cells.length - i) }, (_, k) => i + k));
  }
  return rows;
}

/** Where to scroll so that the row that plays can be read together with the
 *  next one, or null if it can already. One row stays visible above it. */
export function followScroll(row: number, rowHeight: number, scrollTop: number, viewHeight: number): number | null {
  const top = row * rowHeight;
  if (top >= scrollTop && top + 2 * rowHeight <= scrollTop + viewHeight) return null;
  return Math.max(0, top - rowHeight);
}
