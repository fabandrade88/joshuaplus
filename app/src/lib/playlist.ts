import type { SongSummary } from "./types";

/**
 * Playlist order: songs listed in `order` first (in that order), then the
 * remaining songs newest first. Unknown ids in `order` are ignored.
 */
export function orderSongs(pool: SongSummary[], order: readonly string[]): SongSummary[] {
  const newestFirst = [...pool].sort((a, b) => b.createdUnix - a.createdUnix);
  if (order.length === 0) return newestFirst;
  const rank = new Map(order.map((id, i) => [id, i]));
  return newestFirst
    .map((s, i) => ({ s, k: rank.get(s.id) ?? order.length + i }))
    .sort((a, b) => a.k - b.k)
    .map((x) => x.s);
}

/** Moves `id` to `to` (0-based) and returns the new id list. */
export function moveId(ids: readonly string[], id: string, to: number): string[] {
  const out = ids.filter((x) => x !== id);
  if (out.length === ids.length) return [...ids];
  out.splice(Math.max(0, Math.min(to, out.length)), 0, id);
  return out;
}

/**
 * The songs to play through, `list`, with the open one in it. A song that was
 * taken out of the list while it plays keeps the place it had in `before`, so
 * that the list goes on from there.
 */
export function queueAround(list: readonly string[], open: string | undefined, before: readonly string[]): string[] {
  const queue = [...list];
  const place = open === undefined ? -1 : before.indexOf(open);
  if (place < 0 || queue.includes(open!)) return queue;
  const listed = new Set(list);
  const previous = before.slice(0, place).reverse().find((id) => listed.has(id));
  queue.splice(previous === undefined ? 0 : queue.indexOf(previous) + 1, 0, open!);
  return queue;
}

/** Where a row dragged by `offset` pixels from the place `from` would land. */
export function dropPlace(from: number, offset: number, rowHeight: number, count: number): number {
  return Math.min(count - 1, Math.max(0, from + Math.round(offset / rowHeight)));
}

/** How many places the row at `index` makes room by while the one at `from`
 *  is held over `to`: one up, one down or none. */
export function makesRoom(index: number, from: number, to: number): -1 | 0 | 1 {
  if (index > from && index <= to) return -1;
  if (index < from && index >= to) return 1;
  return 0;
}
