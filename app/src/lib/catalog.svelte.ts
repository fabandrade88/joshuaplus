// The user's folders on the phone: what is in them, and songs on their way
// from there into the library. The rest of the interface state is in
// `app.svelte.ts`.
import { confirm } from "@tauri-apps/plugin-dialog";
import { api, isApiError } from "./api";
import { app } from "./app.svelte";
import { folderRows, importedNames, matches, searchText, type FolderRow, type FolderRows } from "./catalogRows";
import { en, type MessageKey } from "./i18n/en";
import { i18n } from "./i18n/index.svelte";
import { lists } from "./lists.svelte";
import type { CatalogFolder, CatalogScan, SongSummary } from "./types";

/** From this many songs on, a search field helps. */
const SEARCH_FROM = 12;
/** A sentence that explains something needs longer than a notice. */
const READING_MS = 9000;

function errorText(code: string | undefined): string {
  const key = `phone.catalog.error.${code}`;
  return key in en ? i18n.t(key as MessageKey) : i18n.error(code);
}

class CatalogStore {
  /** Thousands of songs: replaced as a whole, never changed in place. */
  private listed = $state.raw<CatalogFolder[]>([]);
  readonly folders = $derived(this.listed.map((f) => folderRows(f, i18n.locale)));
  private readonly names = $derived(importedNames(this.listed));

  query = $state("");
  /** Folders whose songs are hidden. */
  folded = $state<string[]>([]);
  /** The system is asking for a folder, or the chosen one is being read. */
  adding = $state(false);
  /** The folder being read again. */
  scanning = $state<string | null>(null);
  /** Songs being copied, by the key of their row. */
  copying = $state<Record<string, true>>({});
  /** Why a folder could not be read (error code). */
  problems = $state<Record<string, string>>({});
  /** The folder just added, until it is scrolled into view. */
  reveal = $state<string | null>(null);
  /** How far the library is scrolled, for when the user comes back to it. */
  scrollTop = 0;

  /** The song that opens as soon as it is copied: the last one tapped. */
  private opening: string | null = null;
  private refreshes = 0;

  readonly searchable = $derived(
    this.query !== "" ||
      (this.folders.length > 0 && this.folders.reduce((n, f) => n + f.rows.length, app.songs.length) > SEARCH_FROM),
  );
  /** The library's songs that match the search. */
  readonly songs = $derived(this.query.trim() ? app.songs.filter((s) => this.finds(s)) : app.songs);

  get busy(): boolean {
    return this.adding || this.scanning !== null || Object.keys(this.copying).length > 0;
  }

  /** The songs of a folder that match the search. */
  found(folder: FolderRows): FolderRow[] {
    return this.query.trim() ? folder.rows.filter((r) => matches(r.search, this.query)) : folder.rows;
  }

  private finds(song: SongSummary): boolean {
    return matches(searchText(`${song.title} ${song.artist ?? ""} ${this.names.get(song.id) ?? ""}`), this.query);
  }

  async refresh(): Promise<void> {
    const refresh = ++this.refreshes;
    const listed = await this.guard(() => api.listCatalog());
    if (listed && refresh === this.refreshes) this.listed = listed;
  }

  /** Lets the user choose a folder; `reopen` is one whose permission was lost. */
  async add(reopen: string | null = null): Promise<void> {
    if (this.adding) return;
    this.adding = true;
    const scan = await this.guard(() => api.addCatalogFolder(reopen));
    if (scan) {
      const known = this.listed.some((f) => f.id === scan.folder);
      await this.scanned(scan);
      app.notify(known ? this.changesText(scan) : i18n.t("phone.catalog.added", { name: scan.name, n: scan.added }), READING_MS);
      this.reveal = scan.folder;
    }
    this.adding = false;
  }

  async rescan(folder: string): Promise<void> {
    if (this.scanning !== null) return;
    this.scanning = folder;
    const scan = await this.guard(() => api.rescanCatalogFolder(folder), folder);
    if (scan) {
      await this.scanned(scan);
      app.notify(this.changesText(scan), READING_MS);
    }
    this.scanning = null;
  }

  private async scanned(scan: CatalogScan): Promise<void> {
    delete this.problems[scan.folder];
    await this.refresh();
  }

  private changesText({ name, added, changed, removed }: CatalogScan): string {
    if (added + changed + removed === 0) return i18n.t("phone.catalog.nothingNew", { name });
    return i18n.t("phone.catalog.changes", { added, changed, removed });
  }

  async remove(folder: FolderRows): Promise<void> {
    const yes = await confirm(i18n.t("phone.catalog.removeConfirm", { name: folder.name }), {
      title: i18n.t("phone.catalog.remove"),
      kind: "warning",
      okLabel: i18n.t("phone.catalog.removeAction"),
      cancelLabel: i18n.t("common.cancel"),
    });
    if (!yes) return;
    await this.guard(() => api.removeCatalogFolder(folder.id));
    delete this.problems[folder.id];
    await this.refresh();
  }

  toggle(folder: string): void {
    this.folded = this.folded.includes(folder) ? this.folded.filter((f) => f !== folder) : [...this.folded, folder];
  }

  /** Copies a song into the library, then opens it. */
  async open(song: FolderRow): Promise<void> {
    this.opening = song.key;
    const id = await this.copy(song);
    // The user may have moved on to another song while this one was copied.
    if (id && this.opening === song.key && app.loadingId === null) await lists.open(id);
  }

  /** Copies a song into the library and separates its instruments. */
  async separate(song: FolderRow): Promise<void> {
    if (app.separationsFull) return app.explainSeparationsFull();
    const id = await this.copy(song);
    if (id) await app.separateSong(id);
  }

  /** The library is no longer on the screen: nothing opens by itself. */
  leave(): void {
    this.opening = null;
  }

  private async copy(song: FolderRow): Promise<string | undefined> {
    if (this.copying[song.key]) return undefined;
    this.copying[song.key] = true;
    const id = await this.guard(() => api.importCatalogSong(song.folder, song.path), song.folder, song.title);
    if (id) await this.refresh(); // the library refreshes itself after an import
    delete this.copying[song.key];
    return id;
  }

  /** Tells what went wrong: a folder that cannot be read says so itself until
   *  it can, and one whose song is gone is read again. */
  private async guard<T>(call: () => Promise<T>, folder?: string, song?: string): Promise<T | undefined> {
    try {
      return await call();
    } catch (e) {
      const code = isApiError(e) ? e.code : undefined;
      const unreadable = folder !== undefined && (code === "folder_denied" || code === "folder_offline");
      if (unreadable) this.problems[folder] = code;
      if (folder !== undefined && code === "file_gone") void this.readAgain(folder);
      // The folder may be far away from the song that was tapped.
      if (song !== undefined) app.notify(`${song}: ${errorText(code)}`);
      else if (!unreadable) app.notify(errorText(code));
      return undefined;
    }
  }

  private async readAgain(folder: string): Promise<void> {
    await api.rescanCatalogFolder(folder).catch(() => null);
    await this.refresh();
  }

  problemText(folder: string): string | null {
    const code = this.problems[folder];
    return code ? errorText(code) : null;
  }
}

export const catalog = new CatalogStore();
