import { describe, expect, it } from "vitest";
import { folderRows, importedNames, matches, searchText, visibleRows } from "./catalogRows";
import type { CatalogFolder, CatalogSong } from "./types";

const song = (path: string, songId: string | null = null): CatalogSong => ({
  path,
  title: path.replace(/^.*\//, "").replace(/\.\w+$/, ""),
  within: path.includes("/") ? path.replace(/\/[^/]*$/, "") : null,
  bytes: 1,
  songId,
  changed: false,
});
const folder = (songs: CatalogSong[]): CatalogFolder => ({ id: "f", name: "Band", songs });

describe("songs of a folder", () => {
  it("are in the order of a file manager, without those of the library", () => {
    const shown = folderRows(folder([song("b/10.mp3"), song("Água.mp3"), song("b/9.mp3"), song("x.mp3", "x-1"), song("azul.mp3")]), "pt-BR");
    expect(shown.rows.map((r) => r.path)).toEqual(["Água.mp3", "azul.mp3", "b/9.mp3", "b/10.mp3"]);
    expect(shown.inLibrary).toBe(1);
  });

  it("have unique keys", () => {
    const keys = folderRows(folder([song("a.mp3"), song("b/a.mp3"), song("a.wav")]), "en").rows.map((r) => r.key);
    expect(new Set(keys).size).toBe(3);
  });

  it("are ready in no time when there are thousands", () => {
    const many = Array.from({ length: 5000 }, (_, i) => song(`Artist ${i % 83}/Ação número ${i}.mp3`));
    const started = performance.now();
    const { rows } = folderRows(folder(many), "pt-BR");
    expect(rows.filter((r) => matches(r.search, "acao 4999"))).toHaveLength(1);
    expect(performance.now() - started).toBeLessThan(1000);
  });
});

describe("search", () => {
  it("ignores case, accents and the order of the words", () => {
    const text = searchText("Tom Jobim · Águas de Março");
    expect(matches(text, "aguas")).toBe(true);
    expect(matches(text, " MARÇO  jobim ")).toBe(true);
    expect(matches(text, "abril")).toBe(false);
    expect(matches(text, "")).toBe(true);
    expect(matches(searchText("東京"), "東京")).toBe(true);
  });

  it("finds a renamed song by the name of its file", () => {
    const names = importedNames([folder([song("Baião.mp3", "s-1"), song("Baião live.mp3", "s-1"), song("other.mp3")])]);
    expect(matches(names.get("s-1") ?? "", "baiao live")).toBe(true);
    expect(names.size).toBe(1);
  });
});

describe("rendered rows", () => {
  it("cover the screen and little more", () => {
    for (let above = -900; above < 5000 * 64 + 900; above += 37) {
      const [first, last] = visibleRows(above, 900, 64, 5000);
      expect(last - first).toBeLessThanOrEqual(48);
      const [top, bottom] = [Math.max(0, Math.floor(above / 64)), Math.min(5000, Math.ceil((above + 900) / 64))];
      if (bottom > top) expect(first <= top && last >= bottom, `at ${above}`).toBe(true);
    }
  });

  it("are none of an empty list, and all of a short one", () => {
    expect(visibleRows(0, 900, 64, 0)).toEqual([0, 0]);
    expect(visibleRows(-300, 900, 64, 5)).toEqual([0, 5]);
  });
});
