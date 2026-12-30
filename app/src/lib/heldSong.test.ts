import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SongView } from "./types";

const api = vi.hoisted(() => ({}) as Record<string, ReturnType<typeof vi.fn>>);

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({ isApiError: () => false, api, events: {} }));

const { app } = await import("./app.svelte");
const { i18n } = await import("./i18n/index.svelte");

describe("the song while a computer records", () => {
  beforeEach(() => {
    i18n.locale = "en";
    for (const name of ["seek", "setLoop", "play", "pause"]) api[name] = vi.fn(async () => undefined);
    app.song = { project: { id: "song", durationSecs: 60, tracks: [], takes: [] }, peaks: [], audioReady: true } as unknown as SongView;
    app.loop = { start: 20, end: 30 };
    app.loopEnabled = false;
    app.toast = null;
    app.transport.positionSecs = 5;
  });

  it("plays straight through: nothing repeats or jumps, and the app says why", async () => {
    app.transport.recording = true;
    await app.toggleLoop();
    await app.setLoopRegion(2, 8);
    await app.seek(40);
    expect(api.setLoop).not.toHaveBeenCalled();
    expect(api.seek).not.toHaveBeenCalled();
    expect([app.loopEnabled, app.loop, app.transport.positionSecs]).toEqual([false, { start: 20, end: 30 }, 5]);
    expect(app.toast).toBe(i18n.t("record.straight"));
  });

  it("repeats and jumps again afterwards", async () => {
    app.transport.recording = false;
    await app.toggleLoop();
    await app.seek(40);
    expect(api.setLoop).toHaveBeenCalledWith(20, 30);
    expect(api.seek).toHaveBeenCalledWith(40);
  });
});
