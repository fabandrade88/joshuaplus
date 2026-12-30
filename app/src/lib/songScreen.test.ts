import { beforeEach, describe, expect, it } from "vitest";
import { songScreen } from "./songScreen.svelte";

beforeEach(() => {
  songScreen.leave(undefined);
  songScreen.enter("a");
});

describe("the parts of an open song", () => {
  it("are as they were left when the same song is opened again", () => {
    songScreen.part = "practice";
    songScreen.leave("a");
    songScreen.enter("a");
    expect(songScreen.part).toBe("practice");
  });
  it("begin with the instruments for another song", () => {
    songScreen.part = "takes";
    songScreen.leave("a");
    songScreen.enter("b");
    expect(songScreen.part).toBe("mix");
  });
  it("stay for the songs of a playlist", () => {
    songScreen.part = "practice"; // the playlist goes on from "a" to "c"
    songScreen.leave("c");
    songScreen.enter("c");
    expect(songScreen.part).toBe("practice");
  });
});
