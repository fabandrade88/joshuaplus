// Names for the pictures of the App Store (?store=1), in the language of the
// picture. All invented: a picture there may not use anybody's songs, and it
// shows only what the phone app can do.
import type { Folder, SongProject, SongSummary } from "../src/lib/types";

interface Names {
  songs: string[];
  artists: string[];
  lists: string[];
  microphone: string;
}

const NAMES: Record<string, Names> = {
  en: {
    songs: ["Sunday Groove", "Paper Boats", "Harbour Lights", "Slow Tide", "Morning Bell", "Copper Wire", "New idea (demo)"],
    artists: ["The Session Band", "Lena Ferro", "Quarto Norte"],
    lists: ["Sunday Band", "Lessons"],
    microphone: "iPhone Microphone",
  },
  "pt-BR": {
    songs: ["Groove de Domingo", "Barcos de Papel", "Luzes do Porto", "Maré Lenta", "Sino da Manhã", "Fio de Cobre", "Ideia nova (demo)"],
    artists: ["The Session Band", "Lena Ferro", "Quarto Norte"],
    lists: ["Banda do Domingo", "Aulas"],
    microphone: "Microfone do iPhone",
  },
  de: {
    songs: ["Sunday Groove", "Papierboote", "Hafenlichter", "Stille Flut", "Morgenglocke", "Kupferdraht", "Neue Idee (Demo)"],
    artists: ["The Session Band", "Lena Ferro", "Quarto Norte"],
    lists: ["Sonntagsband", "Unterricht"],
    microphone: "iPhone-Mikrofon",
  },
};

export const storeNames = (params: URLSearchParams): Names | null =>
  params.get("store") === "1" ? (NAMES[params.get("lang") ?? "en"] ?? NAMES["en"]!) : null;

export function nameForStore(names: Names, project: SongProject, songs: SongSummary[], folders: Folder[]) {
  songs.forEach((s, i) => {
    s.title = names.songs[i] ?? s.title;
    s.artist = names.artists[i % names.artists.length] ?? null;
    if (s.separator !== "none") Object.assign(s, { separator: project.separator, stems: 6 });
  });
  folders.length = names.lists.length; // as many as the phone app keeps
  folders.forEach((f, i) => (f.name = names.lists[i] ?? f.name));
  for (const s of songs) if (!folders.some((f) => f.id === s.folder)) s.folder = null;
  project.title = songs[0]?.title ?? project.title;
  if (project.metadata) project.metadata.artist = songs[0]?.artist ?? null;
  // The phone separates six instruments; the desktop app can do more.
  project.tracks = project.tracks.filter((t) => t.stem !== "acoustic");
  for (const t of project.tracks) t.muted = false;
}
