import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SongView } from "./types";

const exportMix = vi.hoisted(() => vi.fn(async () => "/Exports/Song mix.wav"));
const exportM4a = vi.hoisted(() => vi.fn(async (_click: boolean, progress: (p: number) => void) => (progress(0.75), "/Exports/Song mix.m4a")));

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({
  isApiError: (e: unknown) => typeof (e as { code?: unknown }).code === "string",
  api: { exportMix, listExports: vi.fn(async () => ({ dir: "/Exports", files: [] })) },
  events: {},
}));
vi.mock("./mixEncoder", () => ({ exportM4a }));

const { app } = await import("./app.svelte");

describe("the file of Export audio", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    app.song = { project: { id: "song-1", title: "Song", tracks: [], takes: [] } } as unknown as SongView;
  });

  it("is written by the backend, but for an M4A on a computer", async () => {
    app.info = { phone: false } as unknown as typeof app.info;
    expect(await app.exportMix(true, "wav")).toBe("/Exports/Song mix.wav");
    expect(exportMix).toHaveBeenCalledWith(true, "wav");
    expect(await app.exportMix(false, "m4a")).toBe("/Exports/Song mix.m4a");
    expect(exportM4a).toHaveBeenCalledWith(false, expect.any(Function));
    expect(exportMix).toHaveBeenCalledTimes(1);

    app.info = { phone: true } as unknown as typeof app.info;
    await app.exportMix(false, "m4a");
    expect(exportMix).toHaveBeenLastCalledWith(false, "m4a");
    expect(exportM4a).toHaveBeenCalledTimes(1);
  });

  it("can be exported again after an error", async () => {
    app.info = { phone: false } as unknown as typeof app.info;
    exportM4a.mockRejectedValueOnce(new Error("no AAC encoder"));
    expect(await app.exportMix(false, "m4a")).toBeUndefined();
    expect(app.exportProgress).toBeNull();
    expect(app.toast).toBeTruthy();
    expect(await app.exportMix(false, "m4a")).toBe("/Exports/Song mix.m4a");
  });
});
