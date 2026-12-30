// The microphone of the phone app before a recording: which input it is,
// which of its channels are recorded, and what they hear right now. The
// backend opens and closes it (microphone.rs).
import { api, events, isApiError } from "./api";
import { app, METER_DECAY } from "./app.svelte";
import type { MessageKey } from "./i18n/en";
import { i18n } from "./i18n/index.svelte";
import type { Listening, PhoneInput } from "./types";

const PROBLEMS: Record<string, MessageKey> = {
  microphone_denied: "phone.record.denied",
  no_input: "phone.record.noInput",
  no_audio: "phone.record.stuck",
  sound_stuck: "phone.record.stuck",
};

/** Why the microphone did not open, for the user to read. */
export function microphoneProblem(e: unknown): string {
  return i18n.t(PROBLEMS[isApiError(e) ? e.code : ""] ?? "phone.record.failed");
}

/** One choice of channels: a single one or a pair. */
export interface ChannelChoice {
  first: number;
  stereo: boolean;
}

/** Every pair of neighbours (1 and 2, 3 and 4…) followed by its channels. */
export function channelChoices(channels: number): ChannelChoice[] {
  const choices: ChannelChoice[] = [];
  for (let first = 0; first < channels; first += 2) {
    const pair = first + 1 < channels;
    if (pair) choices.push({ first, stereo: true });
    choices.push({ first, stereo: false });
    if (pair) choices.push({ first: first + 1, stereo: false });
  }
  return choices;
}

export function channelText({ first, stereo }: ChannelChoice): string {
  return stereo ? i18n.t("phone.input.pair", { a: first + 1, b: first + 2 }) : i18n.t("phone.input.channel", { n: first + 1 });
}

/** "AG06MK2 · Channels 1 and 2", or only the name if there is nothing to choose. */
export function inputText(input: Pick<PhoneInput, "name" | "channels" | "firstChannel" | "stereo">): string {
  if (input.channels < 2) return input.name;
  return `${input.name} · ${channelText({ first: input.firstChannel, stereo: input.stereo })}`;
}

class Microphone {
  /** The screen to choose the input is open. */
  choosing = $state(false);
  /** The open microphone; `null` while it opens or changes. */
  listening = $state<Listening | null>(null);
  private levels = $state<number[]>([]);
  problem = $state<string | null>(null);
  private opened = false;

  /** Call it once, when the phone app starts. */
  async init(): Promise<void> {
    await events.onChannelLevels((l) => (this.levels = l.map((v, i) => Math.max(v, (this.levels[i] ?? 0) * METER_DECAY))));
    await events.onMicrophone((now) => {
      if (!this.opened) return;
      this.listening = now;
      if (!now) this.lost();
    });
    // The system may have reloaded this page while the microphone was open.
    await api.closeMicrophone().catch(() => undefined);
  }

  level({ first, stereo }: ChannelChoice): number {
    return Math.max(this.levels[first] ?? 0, stereo ? (this.levels[first + 1] ?? 0) : 0);
  }

  private lost(): void {
    this.opened = false;
    app.songHeld = false;
    this.problem = i18n.t("phone.input.closed");
  }

  async open(): Promise<boolean> {
    this.opened = true;
    app.songHeld = true;
    app.forgetLoop(); // the song is loaded again
    return this.change(() => api.openMicrophone());
  }

  /** Does something that opens the microphone (again). */
  private async change(work: () => Promise<Listening>): Promise<boolean> {
    this.problem = null;
    this.listening = null;
    this.levels = [];
    try {
      const listening = await work();
      if (!this.opened) return false; // closed meanwhile
      this.listening = listening;
      return true;
    } catch (e) {
      this.opened = false;
      app.songHeld = false;
      this.problem = microphoneProblem(e);
      return false;
    }
  }

  /** The backend refuses while a recording runs, and closes it itself then. */
  async close(): Promise<void> {
    const wasOpen = this.opened;
    this.forget();
    this.problem = null;
    if (!wasOpen) return;
    app.songHeld = false;
    await app.guard(() => api.closeMicrophone());
  }

  /** A recording took the microphone over and closes it at its end. */
  forget(): void {
    this.opened = false;
    this.listening = null;
    this.levels = [];
  }

  async chooseInput(id: string): Promise<void> {
    if (this.listening?.inputs.some((i) => i.id === id && !i.active)) await this.change(() => api.chooseInput(id));
  }

  /** The system shows its own list; the microphone changes if the user does. */
  async pickInput(): Promise<void> {
    const now = await app.guard(() => api.pickInput());
    if (now && this.opened) this.listening = now;
  }

  async chooseChannels({ first, stereo }: ChannelChoice): Promise<void> {
    const now = await app.guard(() => api.chooseChannels(first, stereo));
    if (now && this.opened) this.listening = now;
  }
}

export const microphone = new Microphone();
