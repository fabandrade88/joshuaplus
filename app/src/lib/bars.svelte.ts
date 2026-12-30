// The chart of a song's bars on the phone, a screen opened from "Practise".
import { api } from "./api";
import { app } from "./app.svelte";

class BarsStore {
  /** The chart is on the screen. */
  showing = $state(false);
  /** It was opened to choose the part that repeats. */
  choosing = false;

  private loudnessOf = "";
  /** How loud the song is in equal steps (0..255), once that is known. */
  loudness = $state.raw<number[]>([]);

  /** Measures the open song; the last one is kept for the next time. */
  async measure(): Promise<void> {
    const id = app.song?.project.id;
    if (!id || id === this.loudnessOf) return;
    this.loudnessOf = id;
    this.loudness = [];
    // The chart is as useful without it.
    const loudness = await api.songLoudness(id).catch(() => []);
    if (this.loudnessOf === id) this.loudness = loudness;
  }

  open(choosing = false): void {
    this.choosing = choosing;
    this.showing = true;
  }

  close(): void {
    this.showing = false;
  }
}

export const bars = new BarsStore();
