import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SongView, TakeEntry, TakeFinished } from "./types";

const backend = vi.hoisted(() => ({
  finished: null as ((f: unknown) => void) | null,
  api: {} as Record<string, ReturnType<typeof vi.fn>>,
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(async () => true), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({
  isApiError: (e: unknown) => typeof (e as { code?: unknown }).code === "string",
  api: backend.api,
  events: {
    onTakeFinished: async (cb: (f: unknown) => void) => {
      backend.finished = cb;
    },
    onMicrophone: async () => undefined,
    onChannelLevels: async () => undefined,
  },
}));

const { app } = await import("./app.svelte");
const { i18n } = await import("./i18n/index.svelte");
const { takes } = await import("./phoneTakes.svelte");
const { camera } = await import("./camera.svelte");
const { takeVideo } = await import("./takeVideo.svelte");

function take(n: number, active: boolean): TakeEntry {
  return {
    id: `take-${n}`, name: `Take ${n}`, file: `takes/rec-${n}.wav`, offsetSecs: 10, createdUnix: n, gainDb: 0, pan: 0,
    muted: false, solo: false, room: 0, active, shiftMs: 20, lengthSecs: 5, bytes: 1_000_000, filmBytes: null,
  };
}

function song(heard: number[]): SongView {
  const project = { id: "song-1", title: "Song", durationSecs: 60, tracks: [], takes: heard.map((n) => take(n, true)) };
  return { project, peaks: [], audioReady: true } as unknown as SongView;
}

const finished = (f: Partial<TakeFinished>) =>
  backend.finished?.({ ending: "stopped", take: null, error: null, overflowed: false, waited: false, filmLost: false, song: null, ...f });
const saved = (n: number) => ({ id: `take-${n}`, name: `Take ${n}`, songId: "song-1", title: "Song", saturatedDb: null, film: false });

const microphone = {
  inputs: [{ id: "phone", name: "iPhone", active: false }, { id: "usb", name: "AG06", active: true }],
  channels: 4, firstChannel: 1, stereo: false, lowQuality: false, refused: null, canPick: false,
};

beforeEach(async () => {
  i18n.locale = "en";
  Object.assign(backend.api, {
    startTake: vi.fn(async () => ({ fromSecs: 12, microphone })),
    closeMicrophone: vi.fn(async () => undefined),
    closeCamera: vi.fn(async () => undefined),
    openCamera: vi.fn(async (front: boolean) => ({ front, canFlip: true })),
    exportTakeVideo: vi.fn(async () => "/Exports/Song.mp4"),
    stopTake: vi.fn(async () => undefined),
    listTakes: vi.fn(async () => ({ takes: [take(2, true), take(1, false)], newShiftMs: 0, input: null })),
    useTake: vi.fn(async (id: string) => song([Number(id.slice(5))])),
    removeTake: vi.fn(async () => song([])),
    leftRecordings: vi.fn(async () => ({ recovered: [], unsaved: [] })),
    listSongs: vi.fn(async () => []),
    listFolders: vi.fn(async () => []),
    loadSong: vi.fn(async () => song([])),
    play: vi.fn(async () => undefined),
    seek: vi.fn(async () => undefined),
  });
  app.song = song([]);
  app.toast = null;
  Object.assign(camera, { showing: false, view: null, problem: null });
  Object.assign(takes, { phase: "idle", filmed: null, notice: null, list: [], recovered: [], unsaved: [] });
  app.songHeld = false;
  await takes.init();
});

describe("recording on the phone", () => {
  it("keeps the song open from the first press until the take is saved", async () => {
    await takes.start();
    expect([takes.phase, app.songHeld]).toEqual(["recording", true]);
    expect(takes.source).toEqual({ text: "AG06 · Channel 2", lowQuality: false });
    await takes.start();
    expect(backend.api.startTake).toHaveBeenCalledTimes(1);

    const stopped = takes.stop();
    expect(takes.phase).toBe("saving");
    finished({ take: saved(3), song: song([3]) });
    await stopped;
    expect([takes.phase, app.songHeld]).toEqual(["idle", false]);
    expect(app.song?.project.takes?.map((t) => t.id)).toEqual(["take-3"]);
    expect(app.toast).toContain("Take 3");
    expect(takes.notice).toBeNull();
  });

  it("explains a refused microphone and lets the user go on", async () => {
    backend.api.startTake = vi.fn(async () => Promise.reject({ code: "microphone_denied", message: "" }));
    await takes.start();
    expect([takes.phase, app.songHeld]).toEqual(["idle", false]);
    expect(takes.notice).toBe(i18n.t("phone.record.denied"));
  });

  it("says what ended a recording that the user did not stop", async () => {
    await takes.start();
    finished({ ending: "interrupted", take: saved(3), song: song([3]) });
    expect(takes.phase).toBe("idle");
    expect(takes.notice).toBe(i18n.t("phone.record.interrupted", { name: "Take 3" }));

    await takes.start();
    finished({ ending: "stopped", error: { code: "io", message: "" }, song: song([3]) });
    expect(takes.notice).toBe(i18n.t("phone.record.unsaved"));
  });

  it("says when a part of the take is out of time", async () => {
    await takes.start();
    finished({ waited: true, take: saved(3), song: song([3]) });
    expect(takes.notice).toBe(i18n.t("phone.record.waited", { name: "Take 3" }));
  });

  it("films with the open camera, closes it afterwards and offers the video", async () => {
    await camera.show();
    expect(backend.api.openCamera).toHaveBeenLastCalledWith(true);
    await camera.flip();
    expect([camera.view?.front, camera.showing]).toEqual([false, true]);
    await takes.start(true);
    expect(backend.api.startTake).toHaveBeenLastCalledWith(true);
    finished({ take: { ...saved(3), film: true }, song: song([3]) });
    expect([camera.showing, takes.filmed?.id]).toEqual([false, "take-3"]);
    expect(backend.api.closeCamera).toHaveBeenCalled();

    // The sound without its film is worth a word.
    await takes.start(true);
    finished({ take: saved(4), filmLost: true, song: song([4]) });
    expect(takes.notice).toBe(i18n.t("phone.record.filmLost", { name: "Take 4" }));
  });

  it("makes the video of a take after putting the take into the song", async () => {
    await takes.refresh();
    takes.filmed = { ...saved(1), film: true };
    const earlier = takes.list[1];
    if (!earlier) throw new Error("no earlier take");
    await takeVideo.make(earlier);
    expect(backend.api.useTake).toHaveBeenCalledWith("take-1");
    expect(backend.api.exportTakeVideo).toHaveBeenCalledWith("take-1");
    expect([takeVideo.ready, takeVideo.making, takes.filmed, app.exportProgress]).toEqual(["/Exports/Song.mp4", null, null, null]);
    app.song = { ...song([1]), project: { ...song([1]).project, id: "song-2" } };
    expect(takeVideo.ready).toBeNull();
  });

  it("explains a refused camera, and closes one that opens too late", async () => {
    backend.api.openCamera = vi.fn(async () => Promise.reject({ code: "camera_denied", message: "" }));
    await camera.show();
    expect([camera.view, camera.problem]).toEqual([null, i18n.t("phone.camera.denied")]);
    let answer: (v: unknown) => void = () => undefined;
    backend.api.openCamera = vi.fn(() => new Promise((done) => (answer = done)));
    const opening = camera.retry();
    await camera.hide();
    backend.api.closeCamera?.mockClear();
    answer({ front: true, canFlip: true });
    await opening;
    expect(camera.view).toBeNull();
    expect(backend.api.closeCamera).toHaveBeenCalledTimes(1);
  });

  it("does not put a saved take into another song", async () => {
    finished({ take: saved(3), song: { ...song([3]), project: { ...song([3]).project, id: "song-2" } } });
    expect(app.song?.project.takes).toEqual([]);
  });
});

describe("the list of takes", () => {
  it("counts what a deleted song takes along, saved or not", async () => {
    await takes.refresh();
    takes.unsaved = [{ id: "aa", songId: "song-1", title: "Song", createdUnix: 1, lengthSecs: 1, bytes: 1 }];
    expect([takes.countOf("song-1"), takes.countOf("song-2")]).toEqual([3, 0]);
  });

  it("plays an earlier take from where it starts, moved as the user set it", async () => {
    await takes.refresh();
    const earlier = takes.list[1];
    if (!earlier) throw new Error("no earlier take");
    await takes.listen(earlier);
    expect(backend.api.useTake).toHaveBeenCalledWith("take-1");
    expect(backend.api.seek).toHaveBeenCalledWith(9.98);
    expect(backend.api.play).toHaveBeenCalled();
  });

  it("deletes only what the user confirms", async () => {
    const { confirm } = await import("@tauri-apps/plugin-dialog");
    vi.mocked(confirm).mockResolvedValueOnce(false);
    await takes.remove(take(1, false));
    expect(backend.api.removeTake).not.toHaveBeenCalled();
    await takes.remove(take(1, false));
    expect(backend.api.removeTake).toHaveBeenCalledWith("take-1");
  });
});
