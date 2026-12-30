import { beforeEach, describe, expect, it, vi } from "vitest";
import type { TakeSettings } from "./types";

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({ isApiError: () => false, api: { updateTrack: async () => undefined }, events: {} }));

const { i18n } = await import("./i18n/index.svelte");
const { app } = await import("./app.svelte");
const { hearOnly, panExtra, panText, silence, takeExtras } = await import("./phoneMix");

const take = (more: Partial<TakeSettings> = {}): TakeSettings => ({
  id: "take-1", name: "Take 1", file: "takes/rec-1.wav", offsetSecs: 0, createdUnix: 0, gainDb: 0, pan: 0,
  muted: false, solo: false, room: 0, tone: 0, body: 0, ...more,
});

beforeEach(() => {
  i18n.locale = "en";
});

describe("pan", () => {
  it("is easy to put back in the middle", () => {
    const set = vi.fn();
    const pan = panExtra("Bass", 0.5, set);
    [0.03, -0.03, -0.4].forEach(pan.onchange);
    expect(set.mock.calls.flat()).toEqual([0, 0, -0.4]);
    expect([0, 0.3, -1].map(panText)).toEqual(["middle", "30% right", "100% left"]);
  });
});

describe("a take's settings", () => {
  it("are the room and its place, both off for a take as it was played", () => {
    expect(takeExtras(take()).map((e) => [e.label, e.value])).toEqual([["Ambience", 0], ["Left and right", 0]]);
  });
  it("can still turn off a tone match from before", () => {
    const matched = take({ toneEq: [1, 0, 0, 0, 0, 0, 0, 0, 0, 0], tone: 0.4, body: 0.3 });
    expect(takeExtras(matched).map((e) => e.value)).toEqual([0, 0, 0.4, 0.3]);
    expect(takeExtras({ ...matched, tone: 0, body: 0 })).toHaveLength(4);
  });
});

describe("hearing one instrument alone", () => {
  const states = () => app.song?.project.tracks.map((t) => [t.solo, t.muted]);
  beforeEach(() => {
    const tracks = ["guitar", "bass"].map((stem) => ({ stem, file: `${stem}.flac`, gainDb: 0, pan: 0, muted: stem === "guitar", solo: false }));
    app.song = { project: { id: "song-1", tracks } } as unknown as typeof app.song;
  });
  it("is heard also if it was silent, and is silent again afterwards", () => {
    hearOnly(0, true);
    expect(states()).toEqual([[true, false], [false, false]]);
    hearOnly(0, false);
    expect(states()).toEqual([[false, true], [false, false]]);
    hearOnly(1, true);
    hearOnly(1, false);
    expect(states()).toEqual([[false, true], [false, false]]);
  });
  it("leaves a silence that was set or taken back meanwhile", () => {
    hearOnly(0, true);
    silence(0, true);
    silence(0, false);
    hearOnly(0, false);
    expect(states()).toEqual([[false, false], [false, false]]);
  });
});
