import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { RecordingResult, SongView, TransportTick } from "./types";

const api = vi.hoisted(() => ({}) as Record<string, ReturnType<typeof vi.fn>>);

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({ isApiError: () => false, api, events: {} }));

const { app } = await import("./app.svelte");
const { i18n } = await import("./i18n/index.svelte");

const song = (takes: string[]) =>
  ({
    project: { id: "song", durationSecs: 60, tracks: [], takes: takes.map((id) => ({ id })), songGainDb: 0 },
    peaks: [],
    audioReady: true,
  }) as unknown as SongView;

const result = (patch: Partial<RecordingResult> = {}): RecordingResult => ({
  song: song(["take-1"]),
  added: 1,
  overflowed: false,
  saturatedDb: null,
  songDownDb: 0,
  ...patch,
});

/** What the audio engine reports while it plays, counts in or stands still. */
const tick = (patch: Partial<TransportTick>) =>
  (app as unknown as { onTransport(t: TransportTick): void }).onTransport({
    positionSecs: 0,
    playing: false,
    countingIn: false,
    meters: [],
    master: [0, 0],
    songMeter: 0,
    ended: false,
    deviceError: false,
    recording: true,
    ...patch,
  } as TransportTick);

describe("the end of a recording on a computer", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    i18n.locale = "en";
    api.startRecording = vi.fn(async () => 0);
    api.stopRecording = vi.fn(async () => result());
    api.pause = vi.fn(async () => undefined);
    api.loadSong = vi.fn();
    app.song = song([]);
    app.inputs = [{ index: 0, armed: true, canRecord: true }] as unknown as typeof app.inputs;
    app.transport.recording = false;
    app.toast = null;
  });
  afterEach(() => void vi.useRealTimers());

  it("comes by itself with the end of the song, and does not open the next one", async () => {
    app.autoAdvance = true;
    expect(await app.startRecording()).toBe(true);
    // The engine may be asked in the moment before it plays.
    tick({});
    await vi.runAllTimersAsync();
    expect(api.stopRecording).not.toHaveBeenCalled();
    tick({ countingIn: true });
    tick({ playing: true });
    tick({ ended: true });
    expect(api.stopRecording).not.toHaveBeenCalled(); // the last notes are still coming in
    tick({});
    await vi.runAllTimersAsync();
    expect(api.stopRecording).toHaveBeenCalledTimes(1);
    expect(api.loadSong).not.toHaveBeenCalled();
    expect(app.song?.project.takes?.length).toBe(1);
  });

  it("is left to the video studio while it films", async () => {
    await app.startRecording(true);
    tick({ playing: true });
    tick({ ended: true });
    await vi.runAllTimersAsync();
    expect(api.stopRecording).not.toHaveBeenCalled();
  });

  it("says how loud the take is now, and when its hits arrived cut off", async () => {
    api.stopRecording = vi.fn(async () => result({ songDownDb: 9.3, saturatedDb: -15 }));
    await app.startRecording();
    await app.stopRecording();
    expect(app.toast).toBe([i18n.t("record.saved", { n: 1 }), i18n.t("mix.levelledDown", { db: 9 }), i18n.t("record.saturated")].join(" "));

    api.stopRecording = vi.fn(async () => result({ songDownDb: null }));
    await app.startRecording();
    await app.stopRecording();
    expect(app.toast).toBe(i18n.t("record.saved", { n: 1 }));
  });
});
