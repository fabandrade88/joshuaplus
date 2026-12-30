import { beforeEach, describe, expect, it, vi } from "vitest";
import type { TakeSettings } from "./types";

vi.mock("@tauri-apps/plugin-dialog", () => ({ confirm: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));
vi.mock("./api", () => ({ isApiError: () => false, api: {}, events: {} }));

const { app } = await import("./app.svelte");
const { i18n } = await import("./i18n/index.svelte");
const { panExtra, panText, takeExtras } = await import("./phoneMix");

const take = (more: Partial<TakeSettings> = {}): TakeSettings => ({
  id: "take-1", name: "Take 1", file: "takes/rec-1.wav", offsetSecs: 0, createdUnix: 0, gainDb: 0, pan: 0,
  muted: false, solo: false, room: 0, tone: 0, body: 0, ...more,
});

beforeEach(() => {
  i18n.locale = "en";
  app.matchingTone = [];
});

describe("pan", () => {
  it("is easy to put back in the middle", () => {
    const set = vi.fn();
    const pan = panExtra(0.5, set);
    [0.03, -0.03, -0.4].forEach(pan.onchange);
    expect(set.mock.calls.flat()).toEqual([0, 0, -0.4]);
    expect([0, 0.3, -1].map(panText)).toEqual(["C", "R30", "L100"]);
  });
});

describe("a take's settings", () => {
  it("are all off for a take as it was played", () => {
    expect(takeExtras(take()).map((e) => e.value)).toEqual([0, 0, 0, 0]);
  });
  it("measure the original instrument once", () => {
    const tone = (t: TakeSettings) => takeExtras(t)[2]!;
    expect(tone(take()).slow).toBe(true);
    expect(tone(take({ toneEq: [1, 0, 0, 0, 0, 0, 0, 0, 0, 0], tone: 0.4 }))).toMatchObject({ slow: false, value: 0.4 });
    app.matchingTone = ["take-1"];
    expect(tone(take()).busy).toBe(true);
  });
});
