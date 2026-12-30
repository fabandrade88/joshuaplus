// The song screen's keys: Space plays, Enter goes to the start, L repeats,
// and the arrows move one bar. A control in focus comes first.

const FIELDS = 'input, select, textarea, dialog, [role="dialog"]';

/**
 * Whether a key belongs to the control in focus and not to the song.
 * `byKeyboard`: the focus came from the keyboard. After a click on a button
 * Space still plays, as musicians expect.
 */
export function controlTakes(target: Element | null, code: string, byKeyboard: boolean): boolean {
  if (!target) return false;
  if (target.closest(FIELDS)) return true;
  if (code === "Space" || code === "Enter" || code === "NumpadEnter") return byKeyboard && target.closest("button, a[href]") !== null;
  if (code === "ArrowLeft" || code === "ArrowRight") return target.closest('[role="slider"]') !== null;
  return false;
}

/** Where ← or → leads from `pos`: ← goes to the start of the bar that plays
 *  first, and to the one before it when pressed again. Nothing comes after
 *  the last bar. */
export function barStep(cells: readonly { start: number }[], current: number, pos: number, step: 1 | -1): number | null {
  if (cells.length === 0) return null;
  const at = Math.max(0, current);
  const here = cells[at]?.start ?? 0;
  if (step === 1) return cells[at + 1]?.start ?? null;
  return cells[pos - here > 0.4 ? at : Math.max(0, at - 1)]?.start ?? null;
}
