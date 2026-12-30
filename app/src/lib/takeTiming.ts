// Moving a recording that is already made to where it was played. The file
// stays as it is; the backend plays it earlier or later.
import { i18n } from "./i18n/index.svelte";

/** Farthest a take can be moved, and by how much a press of a button does. */
export const MAX_SHIFT_MS = 300;
export const SHIFT_STEP_MS = 5;

/** The song is loaded again for every move, so wait for the last press. */
export const SHIFT_AFTER_MS = 500;

/** Milliseconds; positive is earlier. */
export const clampShift = (ms: number) => Math.min(MAX_SHIFT_MS, Math.max(-MAX_SHIFT_MS, Math.round(ms)));

export function shiftText(ms: number): string {
  if (ms === 0) return i18n.t("phone.takes.timingNone");
  return i18n.t(ms > 0 ? "phone.takes.timingEarlier" : "phone.takes.timingLater", { ms: Math.abs(ms) });
}
