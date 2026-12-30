// The maths behind cutting a video on the phone: where its ends may go.
import { clamp } from "./timeline";
import type { SongPart } from "./types";

/** Shortest video a cut may leave (`MIN_VIDEO_SECS` in the backend). */
export const MIN_VIDEO_SECS = 3;
/** How far a press of a button moves an end without bars to go to. */
export const CUT_STEP_SECS = 0.1;

export type End = keyof SongPart;

export const lengthOf = (part: SongPart): number => part.to - part.from;

/** Nothing is cut off. */
export function isWhole(part: SongPart, whole: SongPart): boolean {
  return part.from <= whole.from && part.to >= whole.to;
}

/** How far an end may go: into what was filmed, and not too near the other. */
function limits(part: SongPart, end: End, whole: SongPart): [number, number] {
  const shortest = Math.min(MIN_VIDEO_SECS, lengthOf(whole));
  return end === "from" ? [whole.from, part.to - shortest] : [part.from + shortest, whole.to];
}

/** Where an end may rest if it goes to `bars`. The ends of the film count
 *  too: they need not lie on a bar. */
function places(part: SongPart, end: End, whole: SongPart, bars: number[]): number[] {
  const [low, high] = limits(part, end, whole);
  return [whole[end], ...bars].filter((t) => t >= low && t <= high).sort((a, b) => a - b);
}

/** The part with one end at `secs`, or at the bar closest to it. */
export function moveEnd(part: SongPart, end: End, secs: number, whole: SongPart, bars: number[]): SongPart {
  if (bars.length === 0) return { ...part, [end]: clamp(secs, ...limits(part, end, whole)) };
  const closest = places(part, end, whole, bars).reduce(
    (best: number | null, t) => (best === null || Math.abs(t - secs) < Math.abs(best - secs) ? t : best),
    null,
  );
  return { ...part, [end]: closest ?? part[end] };
}

/** The part with one end a bar, or a little, earlier (−1) or later (1). */
export function stepEnd(part: SongPart, end: End, by: 1 | -1, whole: SongPart, bars: number[]): SongPart {
  if (bars.length === 0) return moveEnd(part, end, part[end] + by * CUT_STEP_SECS, whole, bars);
  const there = places(part, end, whole, bars).filter((t) => (t - part[end]) * by > 0.001);
  return { ...part, [end]: (by > 0 ? there[0] : there[there.length - 1]) ?? part[end] };
}
