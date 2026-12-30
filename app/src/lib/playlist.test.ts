import { describe, expect, it } from "vitest";
import { dropPlace, makesRoom, moveId, orderSongs, queueAround } from "./playlist";
import type { SongSummary } from "./types";

const song = (id: string, createdUnix: number): SongSummary => ({
  id,
  title: id,
  bpm: 120,
  durationSecs: 60,
  separator: "neural:htdemucs_6s",
  stems: 6,
  createdUnix,
  folder: "f",
});

describe("orderSongs", () => {
  const pool = [song("a", 1), song("b", 2), song("c", 3), song("d", 4)];

  it("defaults to newest first", () => {
    expect(orderSongs(pool, []).map((s) => s.id)).toEqual(["d", "c", "b", "a"]);
  });

  it("follows the saved order, then appends new songs newest first", () => {
    expect(orderSongs(pool, ["b", "a"]).map((s) => s.id)).toEqual(["b", "a", "d", "c"]);
  });

  it("ignores ids that are not in the folder", () => {
    expect(orderSongs(pool, ["ghost", "c"]).map((s) => s.id)).toEqual(["c", "d", "b", "a"]);
  });
});

describe("moveId", () => {
  it("moves within bounds", () => {
    expect(moveId(["a", "b", "c"], "c", 0)).toEqual(["c", "a", "b"]);
    expect(moveId(["a", "b", "c"], "a", 99)).toEqual(["b", "c", "a"]);
    expect(moveId(["a", "b"], "zz", 0)).toEqual(["a", "b"]);
  });
});

describe("queueAround", () => {
  it("is the list while the open song is in it", () => {
    expect(queueAround(["a", "b", "c"], "b", ["c", "b", "a"])).toEqual(["a", "b", "c"]);
    expect(queueAround(["a", "b"], undefined, ["a", "x"])).toEqual(["a", "b"]);
    expect(queueAround([], undefined, [])).toEqual([]);
  });

  it("goes on after the place of a song that was taken out", () => {
    expect(queueAround(["a", "c"], "b", ["a", "b", "c"])).toEqual(["a", "b", "c"]);
    expect(queueAround(["b", "c"], "a", ["a", "b", "c"])).toEqual(["a", "b", "c"]);
    expect(queueAround(["a", "b"], "c", ["a", "b", "c"])).toEqual(["a", "b", "c"]);
    expect(queueAround([], "a", ["a", "b"])).toEqual(["a"]);
  });

  it("keeps that place when the rest of the list changes too", () => {
    // Out went "c", then "b", and the others changed places.
    expect(queueAround(["d", "a", "e"], "c", ["a", "b", "c", "d", "e"])).toEqual(["d", "a", "c", "e"]);
  });

  it("does not invent a place for a song from somewhere else", () => {
    expect(queueAround(["a", "b"], "x", ["a", "b"])).toEqual(["a", "b"]);
  });
});

describe("dragging a row", () => {
  it("lands on the nearest place inside the list", () => {
    expect(dropPlace(2, 0, 64, 10)).toBe(2);
    expect(dropPlace(2, 31, 64, 10)).toBe(2);
    expect(dropPlace(2, 33, 64, 10)).toBe(3);
    expect(dropPlace(2, -130, 64, 10)).toBe(0);
    expect(dropPlace(2, 9_999, 64, 10)).toBe(9);
    expect(dropPlace(0, 500, 64, 1)).toBe(0);
  });

  it("shows the order that letting go makes", () => {
    const ids = ["a", "b", "c", "d", "e"];
    for (let from = 0; from < ids.length; from++) {
      for (let to = 0; to < ids.length; to++) {
        const shown: string[] = [];
        ids.forEach((id, i) => (shown[i === from ? to : i + makesRoom(i, from, to)] = id));
        expect(shown).toEqual(moveId(ids, ids[from]!, to));
      }
    }
  });
});
