import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Listening } from "./types";

const backend = vi.hoisted(() => ({
  changed: null as ((now: unknown) => void) | null,
  levels: null as ((l: number[]) => void) | null,
  api: {} as Record<string, ReturnType<typeof vi.fn>>,
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({
  isApiError: (e: unknown) => typeof (e as { code?: unknown }).code === "string",
  api: backend.api,
  events: {
    onMicrophone: async (cb: (now: unknown) => void) => (backend.changed = cb),
    onChannelLevels: async (cb: (l: number[]) => void) => (backend.levels = cb),
  },
}));

const { app } = await import("./app.svelte");
const { i18n } = await import("./i18n/index.svelte");
const { channelChoices, inputText, microphone } = await import("./microphone.svelte");

const heard = (active: string, channels: number): Listening => ({
  inputs: ["phone", "usb"].map((id) => ({ id, name: id, active: id === active })),
  channels, firstChannel: 0, stereo: channels > 1, lowQuality: false, refused: null, canPick: false,
});

beforeEach(async () => {
  i18n.locale = "en";
  Object.assign(backend.api, {
    openMicrophone: vi.fn(async () => heard("phone", 1)),
    closeMicrophone: vi.fn(async () => undefined),
    chooseInput: vi.fn(async () => heard("usb", 4)),
    chooseChannels: vi.fn(async (firstChannel: number, stereo: boolean) => ({ ...heard("usb", 4), firstChannel, stereo })),
  });
  microphone.forget();
  app.songHeld = false;
  await microphone.init();
});

describe("the sound check", () => {
  it("offers pairs of channels and each one alone", () => {
    const text = (n: number) => channelChoices(n).map((c) => `${c.first + 1}${c.stereo ? "+" : ""}`).join(" ");
    expect([text(0), text(1), text(2), text(3), text(4)]).toEqual(["", "1", "1+ 1 2", "1+ 1 2 3", "1+ 1 2 3+ 3 4"]);
  });

  it("names the channels only if there is a choice", () => {
    expect(inputText({ name: "iPhone", channels: 1, firstChannel: 0, stereo: false })).toBe("iPhone");
    expect(inputText({ name: "AG06", channels: 4, firstChannel: 2, stereo: true })).toBe("AG06 · Channels 3 and 4, stereo");
  });

  it("holds the song while the microphone is open", async () => {
    await microphone.open();
    expect([app.songHeld, microphone.listening?.channels]).toEqual([true, 1]);
    await microphone.chooseInput("phone");
    expect(backend.api.chooseInput).not.toHaveBeenCalled();
    await microphone.chooseInput("usb");
    await microphone.chooseChannels({ first: 1, stereo: false });
    expect([microphone.listening?.firstChannel, microphone.listening?.stereo]).toEqual([1, false]);
    backend.levels?.([0.1, 0.8, 0, 0]);
    expect([microphone.level({ first: 1, stereo: false }), microphone.level({ first: 0, stereo: true })]).toEqual([0.8, 0.8]);
    await microphone.close();
    expect([app.songHeld, microphone.listening]).toEqual([false, null]);
  });

  it("takes what the user picks from the system's own list", async () => {
    backend.api.pickInput = vi.fn(async () => heard("usb", 2));
    await microphone.open();
    await microphone.pickInput();
    expect(microphone.listening?.channels).toBe(2);
  });

  it("says when the phone's sound does not answer", async () => {
    backend.api.openMicrophone = vi.fn(async () => Promise.reject({ code: "sound_stuck", message: "" }));
    expect(await microphone.open()).toBe(false);
    expect([app.songHeld, microphone.problem]).toEqual([false, i18n.t("phone.record.stuck")]);
  });

  it("ends the loop, which the backend forgets with the song", async () => {
    app.loop = { start: 1, end: 3 };
    app.loopEnabled = true;
    await microphone.open();
    expect([app.loop, app.loopEnabled]).toEqual([null, false]);
  });

  it("follows an interface that comes or goes, and says when the microphone closed", async () => {
    await microphone.open();
    backend.changed?.(heard("usb", 2));
    expect(microphone.listening?.channels).toBe(2);
    backend.changed?.(null);
    expect([app.songHeld, microphone.problem]).toEqual([false, i18n.t("phone.input.closed")]);
  });

  it("gives the song back if the microphone is refused", async () => {
    backend.api.openMicrophone = vi.fn(async () => Promise.reject({ code: "microphone_denied", message: "" }));
    expect(await microphone.open()).toBe(false);
    expect([app.songHeld, microphone.problem]).toEqual([false, i18n.t("phone.record.denied")]);
  });

  it("ignores a microphone that opens after the screen was closed", async () => {
    let answer: (l: Listening) => void = () => undefined;
    backend.api.openMicrophone = vi.fn(() => new Promise<Listening>((done) => (answer = done)));
    const opening = microphone.open();
    await microphone.close();
    answer(heard("phone", 1));
    await opening;
    expect([app.songHeld, microphone.listening]).toEqual([false, null]);
    expect(backend.api.closeMicrophone).toHaveBeenCalled();
  });
});
