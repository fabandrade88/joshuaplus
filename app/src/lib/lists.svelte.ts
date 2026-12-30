// Playlists on the phone: which one the open song is played from, and changes
// to them. A playlist is what the desktop app calls a folder; on the phone
// that word stands for a folder of the system (see `catalog.svelte.ts`).
import { confirm } from "@tauri-apps/plugin-dialog";
import { untrack } from "svelte";
import { app, type FolderKey } from "./app.svelte";
import { i18n } from "./i18n/index.svelte";
import { moveId, queueAround } from "./playlist";
import type { Folder } from "./types";

/** The most playlists there can be (`MAX_FOLDERS` of the backend). */
export const MAX_LISTS = 200;
const FROM_KEY = "joshua.playedFrom";

function remembered(): string {
  try {
    return localStorage.getItem(FROM_KEY) ?? "all";
  } catch {
    return "all";
  }
}

class ListsStore {
  /** Where the open song was opened from: a playlist, or "all" for the
   *  library. Kept, because the system may reload this page while the
   *  backend plays on. */
  private from = $state<FolderKey>(remembered());
  /** The songs to play through, the open one among them. */
  private queue = $state.raw<string[]>([]);
  /** Songs are being moved. */
  changing = $state(false);
  /** The library shows all playlists, not only the first ones. */
  unfolded = $state(false);
  /** How far a playlist is scrolled, for when the user comes back to it. */
  scrolled = { list: "", top: 0 };

  /** The playlist the open song is played from. */
  readonly playing: Folder | undefined = $derived(app.folderById(this.from));
  /** Place of the open song in the queue, or -1. */
  readonly place = $derived(this.queue.indexOf(app.song?.project.id ?? ""));

  /** The song `steps` after the open one, before it if negative. */
  neighbour(steps: number): string | undefined {
    return this.place < 0 ? undefined : this.queue[this.place + steps];
  }

  get length(): number {
    return this.queue.length;
  }

  /** The queue as it is now. Without the library there is none yet. */
  follow(): string[] | null {
    if (app.songs.length === 0) return null;
    const list = app.songsIn(this.playing?.id ?? "all").map((s) => s.id);
    const queue = queueAround(list, app.song?.project.id, untrack(() => this.queue));
    this.queue = queue;
    return queue;
  }

  private playFrom(from: FolderKey): void {
    this.from = from;
    try {
      localStorage.setItem(FROM_KEY, from ?? "all");
    } catch {
      // Only needed after the page was reloaded.
    }
  }

  /** Opens a song of a playlist, or of the library, which plays on from
   *  there. Coming back to the open song through the library changes nothing. */
  async open(id: string, from: FolderKey = "all", autoplay = false): Promise<void> {
    const before = this.from;
    if (from !== "all" || app.song?.project.id !== id) this.playFrom(from);
    await app.openSong(id, autoplay);
    if (app.song?.project.id !== id) this.playFrom(before);
  }

  /** Plays a playlist from its first song. */
  async play(list: string): Promise<void> {
    const first = app.songsIn(list)[0];
    if (!first) return;
    if (app.song?.project.id === first.id) await app.seek(0);
    await this.open(first.id, list, true);
  }

  /** Goes to the song before or after; it plays if this one does. */
  async step(steps: number): Promise<void> {
    const id = this.neighbour(steps);
    if (id) await app.openSong(id, app.transport.playing);
  }

  /** Moves songs to the end of a playlist, in the order given. */
  async add(list: string, songs: string[]): Promise<void> {
    if (this.changing) return;
    this.changing = true;
    const order = app.songsIn(list).map((s) => s.id);
    for (const id of songs) {
      if (!(await app.moveSong(id, list))) break; // the reason is on the screen
      order.push(id);
    }
    await app.reorderFolder(list, order);
    this.changing = false;
  }

  /** Takes a song out of its playlist; it stays in the library. */
  async takeOut(song: string): Promise<void> {
    await app.moveSong(song, null);
  }

  async moveTo(list: string, song: string, place: number): Promise<void> {
    await app.reorderFolder(list, moveId(app.songsIn(list).map((s) => s.id), song, place));
  }

  /** Deletes a playlist, once the user agrees. */
  async remove(list: Folder): Promise<void> {
    const yes = await confirm(i18n.t("phone.lists.deleteConfirm", { name: list.name }), {
      title: i18n.t("phone.lists.delete"),
      kind: "warning",
      okLabel: i18n.t("phone.lists.delete"),
      cancelLabel: i18n.t("common.cancel"),
    });
    if (!yes) return;
    this.changing = true;
    await app.deleteFolder(list.id);
    this.changing = false;
  }
}

export const lists = new ListsStore();
