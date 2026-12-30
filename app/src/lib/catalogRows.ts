// The songs of the user's folders as rows: order, search, and which rows of
// a long list are worth rendering.
import type { CatalogFolder, CatalogSong } from "./types";

/** A song of a folder that is not in the library yet. */
export interface FolderRow extends CatalogSong {
  /** Unique among all folders. */
  key: string;
  folder: string;
  /** Text it is found by. */
  search: string;
}

export interface FolderRows {
  id: string;
  name: string;
  rows: FolderRow[];
  /** Songs of the folder that are in the library, which shows them. */
  inLibrary: number;
}

/** Text without case and accents: "Aguas" finds "Águas". */
export function searchText(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** Whether every word of the query is somewhere in the text. */
export function matches(search: string, query: string): boolean {
  return searchText(query)
    .split(/\s+/)
    .every((word) => search.includes(word));
}

/** The songs of a folder in the order of their files, as a file manager
 *  shows them. A song of the library has its row there, not here too. */
export function folderRows(folder: CatalogFolder, locale: string): FolderRows {
  const order = new Intl.Collator(locale, { numeric: true, sensitivity: "base" });
  const rows = folder.songs
    .filter((s) => !s.songId)
    .map((s) => ({ ...s, key: `${folder.id}/${s.path}`, folder: folder.id, search: searchText(`${s.title} ${s.within ?? ""}`) }))
    .sort((a, b) => order.compare(a.path, b.path));
  return { id: folder.id, name: folder.name, rows, inLibrary: folder.songs.length - rows.length };
}

/** Names of the files that became songs, by the id of the song: a song whose
 *  title was changed is still found by the name of its file. */
export function importedNames(folders: CatalogFolder[]): Map<string, string> {
  const names = new Map<string, string>();
  for (const song of folders.flatMap((f) => f.songs)) {
    if (song.songId) names.set(song.songId, `${names.get(song.songId) ?? ""} ${searchText(song.title)}`);
  }
  return names;
}

/** Rows rendered outside the screen on each side, and the step in which the
 *  rendered part moves, so that scrolling does not work on every frame. */
const SPARE = 8;

/** Which rows to render: `[first, last)`. `above` is how much of the list has
 *  scrolled past the top of the screen (negative while it is further down). */
export function visibleRows(above: number, screen: number, rowHeight: number, count: number): [number, number] {
  const step = (row: number) => Math.floor(row / SPARE) * SPARE;
  const clamp = (row: number) => Math.min(count, Math.max(0, row));
  const first = clamp(step(above / rowHeight) - SPARE);
  const last = clamp(step((above + screen) / rowHeight) + 2 * SPARE);
  return [first, last];
}
