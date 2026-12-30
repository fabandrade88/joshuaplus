import { beforeEach, describe, expect, it, vi } from "vitest";
import type { JobUpdate, SongSummary } from "./types";

const backend = vi.hoisted(() => ({ api: {} as Record<string, ReturnType<typeof vi.fn>>, message: vi.fn(async () => undefined) }));

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(async () => true), message: backend.message, open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({ isApiError: () => false, api: backend.api, events: {} }));

const { app } = await import("./app.svelte");
const { catalog } = await import("./catalog.svelte");

const song = (n: number, separated: boolean): SongSummary => ({
  id: `s${n}`, title: `Song ${n}`, bpm: 120, durationSecs: 60, separator: separated ? "htdemucs_6s" : "none", stems: 1, createdUnix: n, folder: null,
});
const library = (separated: number, whole: number) =>
  Array.from({ length: separated + whole }, (_, i) => song(i, i < separated));
const queued = (songId: string) => ({ id: 1, kind: "separation", status: "queued", songId }) as unknown as JobUpdate;

beforeEach(() => {
  backend.message.mockClear();
  Object.assign(backend.api, {
    separateSong: vi.fn(async () => null),
    importCatalogSong: vi.fn(async () => "copied"),
    listCatalog: vi.fn(async () => []),
  });
  app.info = { phone: true, modelInstalled: true, limits: { separatedSongs: 10, lists: 2, takes: 5 } } as typeof app.info;
  app.jobs = [];
});

describe("the limit of separated songs", () => {
  it("lets the tenth song through and explains itself at the eleventh", async () => {
    app.songs = library(9, 2);
    await app.separateSong("s9");
    expect(backend.api.separateSong).toHaveBeenCalledWith("s9");

    app.songs = library(10, 1);
    await app.separateSong("s10");
    expect(backend.api.separateSong).toHaveBeenCalledTimes(1);
    expect(backend.message).toHaveBeenCalledOnce();
  });

  it("counts the songs in the queue, each once", () => {
    app.songs = library(9, 2);
    app.jobs = [queued("s9")];
    expect([app.separatedCount, app.separationsFull]).toEqual([10, true]);
    app.jobs = [queued("s3")]; // just finished: separated, and still in the queue
    expect([app.separatedCount, app.separationsFull]).toEqual([9, false]);
  });

  it("copies no song from a folder that it cannot separate then", async () => {
    app.songs = library(10, 0);
    await catalog.separate({ key: "k", folder: "f", path: "a.mp3", title: "A", search: "a" } as Parameters<typeof catalog.separate>[0]);
    expect(backend.api.importCatalogSong).not.toHaveBeenCalled();
    expect(backend.message).toHaveBeenCalledOnce();
  });

  it("does not exist on a computer", () => {
    app.info = { phone: false, limits: { separatedSongs: null, lists: null, takes: 10 } } as typeof app.info;
    app.songs = library(60, 0);
    expect(app.separationsFull).toBe(false);
  });
});
