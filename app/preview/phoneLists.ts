// The user's playlists (the desktop app's folders) in the UI preview: they
// change like the backend's.
//
// URL parameters: ?state=list opens one &lists=none|many (many: 30 playlists,
//   the first with 400 songs) &queue=1 logs what the backend is told to play
import type { Folder, FolderColor, SongSummary } from "../src/lib/types";

const COLORS: FolderColor[] = ["amber", "rose", "violet", "green", "cyan", "slate"];

interface Args {
  id: string;
  name: string | null;
  color: FolderColor | null;
  folder: string | null;
  order: string[];
  songs: string[];
  autoAdvance: boolean;
}

export function mockLists(folders: Folder[], songs: SongSummary[], params: URLSearchParams) {
  if (params.get("lists") === "none") {
    folders.length = 0;
    for (const s of songs) s.folder = null;
  }
  if (params.get("lists") === "many") {
    const words = ["Águas", "Night", "Saudade", "Straße", "Blues", "River", "Funk", "Luz", "Zeit", "Coração"];
    for (let i = 0; i < 400; i++) {
      const base = songs[i % 7]!;
      const title = `${words[i % 10]} ${words[(i * 7 + 3) % 10]} ${i + 1}`;
      songs.push({ ...base, id: `many-${i}`, title, separator: "none", createdUnix: -i, folder: folders[0]!.id });
    }
    for (let i = 0; i < 27; i++) {
      folders.push({ id: `list-${i}`, name: `${words[i % 10]} ${2000 + i}`, color: COLORS[i % 6]!, createdUnix: 10 + i, order: [] });
    }
  }

  return function answer(cmd: string, args: Partial<Args>): unknown {
    const folder = folders.find((f) => f.id === args.id);
    switch (cmd) {
      case "list_songs":
        return songs.map((s) => ({ ...s }));
      case "list_folders":
        return folders.map((f) => ({ ...f }));
      case "create_folder": {
        const made: Folder = { id: `new-${folders.length}`, name: args.name ?? "", color: args.color ?? "amber", createdUnix: 100 + folders.length, order: [] };
        folders.push(made);
        return { ...made };
      }
      case "update_folder":
        if (folder) Object.assign(folder, { name: args.name ?? folder.name, color: args.color ?? folder.color });
        return { ...folder };
      case "delete_folder":
        for (const s of songs) if (s.folder === args.id) s.folder = null;
        folders.splice(folders.indexOf(folder!), 1);
        return null;
      case "move_song":
        songs.find((s) => s.id === args.id)!.folder = args.folder ?? null;
        return null;
      case "reorder_folder":
        folder!.order = (args.order ?? []).filter((id) => songs.some((s) => s.id === id && s.folder === args.id));
        return [...folder!.order];
      case "set_play_queue":
        if (params.get("queue") === "1") {
          ((window as unknown as { queues: unknown[] }).queues ??= []).push({ songs: args.songs, autoAdvance: args.autoAdvance });
        }
        return null;
      default:
        return undefined;
    }
  };
}
