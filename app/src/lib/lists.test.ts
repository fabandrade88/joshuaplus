import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Folder, SongSummary, SongView } from "./types";

const backend = vi.hoisted(() => ({ api: {} as Record<string, ReturnType<typeof vi.fn>>, agrees: true }));

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(async () => backend.agrees), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({
  isApiError: (e: unknown) => typeof (e as { code?: unknown }).code === "string",
  api: backend.api,
  events: {},
}));

const { app } = await import("./app.svelte");
const { lists } = await import("./lists.svelte");

/** The library on disk. */
let songs: SongSummary[];
let folders: Folder[];

const song = (id: string, createdUnix: number, folder: string | null): SongSummary => ({
  id, title: id.toUpperCase(), bpm: 120, durationSecs: 60, separator: "none", stems: 1, createdUnix, folder,
});
const view = (id: string) =>
  ({ project: { id, title: id, tracks: [], takes: [], folder: songs.find((s) => s.id === id)?.folder }, peaks: [], audioReady: true }) as unknown as SongView;
const ids = (list: string) => app.songsIn(list).map((s) => s.id);

beforeEach(async () => {
  // Newest first, the library is a, b, c, d, e.
  songs = [song("a", 9, "sunday"), song("b", 8, "sunday"), song("c", 7, "sunday"), song("d", 6, "band"), song("e", 5, null)];
  folders = [
    { id: "sunday", name: "Sunday", color: "amber", createdUnix: 1, order: ["c", "a", "b"] },
    { id: "band", name: "Band", color: "rose", createdUnix: 2, order: [] },
  ];
  backend.agrees = true;
  Object.assign(backend.api, {
    listSongs: vi.fn(async () => songs.map((s) => ({ ...s }))),
    listFolders: vi.fn(async () => folders.map((f) => ({ ...f }))),
    loadSong: vi.fn(async (id: string) => view(id)),
    play: vi.fn(async () => null),
    seek: vi.fn(async () => null),
    moveSong: vi.fn(async (id: string, folder: string | null) => {
      songs.find((s) => s.id === id)!.folder = folder;
      return null;
    }),
    reorderFolder: vi.fn(async (_id: string, order: string[]) => order),
    deleteFolder: vi.fn(async (id: string) => {
      for (const s of songs) if (s.folder === id) s.folder = null;
      folders = folders.filter((f) => f.id !== id);
      return null;
    }),
  });
  app.info = { phone: true, workspace: "/library" } as typeof app.info;
  app.song = null;
  app.goHome();
  await app.refreshLibrary();
  await lists.open("e");
  lists.follow();
});

describe("what plays next", () => {
  it("is the list the song was opened from, wherever the user looks", async () => {
    expect(lists.follow()).toEqual(["a", "b", "c", "d", "e"]);
    app.openFolder("sunday");
    expect(lists.follow()).toEqual(["a", "b", "c", "d", "e"]);

    await lists.open("a", "sunday");
    expect(lists.follow()).toEqual(["c", "a", "b"]);
    expect([lists.playing?.name, lists.place, lists.neighbour(-1), lists.neighbour(1)]).toEqual(["Sunday", 1, "c", "b"]);
    app.goHome();
    expect(lists.follow()).toEqual(["c", "a", "b"]);
  });

  it("stays when the user comes back to the open song through the library", async () => {
    await lists.open("a", "sunday");
    await lists.open("a");
    expect(lists.follow()).toEqual(["c", "a", "b"]);
    await lists.open("b");
    expect(lists.follow()).toEqual(["a", "b", "c", "d", "e"]);
    expect(lists.playing).toBeUndefined();
  });

  it("stays when the other song cannot be opened", async () => {
    await lists.open("a", "sunday");
    backend.api.loadSong!.mockRejectedValue({ code: "not_found", message: "" });
    await lists.open("e");
    expect(app.song?.project.id).toBe("a");
    expect(lists.follow()).toEqual(["c", "a", "b"]);
  });

  it("follows the changes of the list", async () => {
    await lists.open("a", "sunday");
    lists.follow();
    await lists.moveTo("sunday", "a", 0);
    expect(lists.follow()).toEqual(["a", "c", "b"]);
    await lists.add("sunday", ["e", "d"]);
    expect(lists.follow()).toEqual(["a", "c", "b", "e", "d"]);
    // The open song leaves the list, and the list goes on.
    await lists.takeOut("a");
    expect(ids("sunday")).toEqual(["c", "b", "e", "d"]);
    expect([lists.follow(), lists.neighbour(1)]).toEqual([["a", "c", "b", "e", "d"], "c"]);
  });

  it("is the library once the list is deleted", async () => {
    await lists.open("a", "sunday");
    await lists.remove(folders[0]!);
    expect(lists.follow()).toEqual(["a", "b", "c", "d", "e"]);
  });

  it("is not known before the library is", async () => {
    app.songs = [];
    expect(lists.follow()).toBeNull();
  });
});

describe("changing a list", () => {
  it("adds songs at the end in the order they were chosen", async () => {
    await lists.add("band", ["e", "a"]);
    expect(ids("band")).toEqual(["d", "e", "a"]);
    expect(backend.api.reorderFolder).toHaveBeenLastCalledWith("band", ["d", "e", "a"]);
    expect(ids("sunday")).toEqual(["c", "b"]);
  });

  it("keeps what was added when one song fails", async () => {
    backend.api.moveSong!.mockImplementationOnce(async () => null).mockRejectedValueOnce({ code: "io", message: "" });
    await lists.add("band", ["e", "a", "b"]);
    expect(ids("band")).toEqual(["d", "e"]);
    expect(lists.changing).toBe(false);
  });

  it("keeps the last of two quick changes, whichever answer comes first", async () => {
    const answers: (() => void)[] = [];
    backend.api.reorderFolder!.mockImplementation((_id: string, order: string[]) => new Promise((r) => answers.push(() => r(order))));
    const first = lists.moveTo("sunday", "b", 0);
    const second = lists.moveTo("sunday", "a", 0);
    expect(ids("sunday")).toEqual(["a", "b", "c"]);
    await vi.waitFor(() => expect(answers).toHaveLength(1));
    answers[0]!();
    await first;
    expect(ids("sunday")).toEqual(["a", "b", "c"]);
    await vi.waitFor(() => expect(answers).toHaveLength(2)); // one after the other
    answers[1]!();
    await second;
    expect(ids("sunday")).toEqual(["a", "b", "c"]);
  });

  it("asks before it deletes a list", async () => {
    backend.agrees = false;
    await lists.remove(folders[0]!);
    expect(backend.api.deleteFolder).not.toHaveBeenCalled();
  });
});

describe("playing a list", () => {
  it("starts with its first song, from the beginning", async () => {
    await lists.play("sunday");
    expect(app.song?.project.id).toBe("c");
    expect(backend.api.play).toHaveBeenCalledTimes(1);
    app.transport.positionSecs = 30;
    await lists.play("sunday");
    expect(app.transport.positionSecs).toBe(0);
    await lists.play("nothing");
    expect(backend.api.loadSong).toHaveBeenCalledTimes(2); // e and c
  });

  it("goes to the next song without starting one that was paused", async () => {
    await lists.play("sunday");
    lists.follow();
    backend.api.play!.mockClear();
    app.transport.playing = false;
    await lists.step(1);
    expect(app.song?.project.id).toBe("a");
    expect(backend.api.play).not.toHaveBeenCalled();
    app.transport.playing = true;
    await lists.step(-1);
    expect(app.song?.project.id).toBe("c");
    expect(backend.api.play).toHaveBeenCalledTimes(1);
    await lists.step(-1);
    expect(app.song?.project.id).toBe("c");
  });
});
