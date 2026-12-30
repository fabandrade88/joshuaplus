// The recordings of the open song on a computer: the ones in the mixer and the
// earlier ones of the same inputs. The phone app has its own (phoneTakes).
import { api } from "./api";
import { app } from "./app.svelte";
import { SHIFT_AFTER_MS, clampShift } from "./takeTiming";
import type { TakeEntry } from "./types";

class KeptTakes {
  /** The list is on the screen. */
  open = $state(false);
  /** The newest first. */
  list = $state<TakeEntry[]>([]);
  /** Inputs that were recorded together count once. */
  recordings = $state(0);
  /** The song loads again with other takes. */
  changing = $state(false);
  private shiftTimer: ReturnType<typeof setTimeout> | undefined;

  get most(): number {
    return app.info?.limits.takes ?? 0;
  }

  async refresh(): Promise<void> {
    const song = app.song?.project.id;
    const found = song ? await api.listTakes().catch(() => null) : null;
    if (app.song?.project.id !== song) return; // another song was opened meanwhile
    this.list = found?.takes ?? [];
    this.recordings = found?.recordings ?? 0;
    if (this.list.length === 0) this.open = false;
  }

  use(take: TakeEntry): Promise<void> {
    return this.change(() => app.useTake(take.id));
  }

  remove(take: TakeEntry): Promise<void> {
    return this.change(() => app.deleteTake(take.id));
  }

  /** Moves the take that is heard, in milliseconds (positive: earlier). */
  shift(take: TakeEntry, ms: number): void {
    take.shiftMs = clampShift(ms);
    clearTimeout(this.shiftTimer);
    this.shiftTimer = setTimeout(() => void this.change(() => app.shiftTake(take.id, take.shiftMs)), SHIFT_AFTER_MS);
  }

  private async change(what: () => Promise<void>): Promise<void> {
    if (this.changing || app.recording) return;
    clearTimeout(this.shiftTimer);
    this.changing = true;
    await what();
    this.changing = false;
  }
}

export const keptTakes = new KeptTakes();
