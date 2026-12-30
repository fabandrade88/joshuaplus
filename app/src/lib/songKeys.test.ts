import { describe, expect, it } from "vitest";
import { barStep, controlTakes } from "./songKeys";

/** An element in focus, seen through the selectors that match it. */
const inside = (...parts: string[]) => ({ closest: (sel: string) => (sel.split(", ").some((s) => parts.includes(s)) ? {} : null) }) as unknown as Element;

describe("keys of the song screen", () => {
  it("belong to the song when nothing is in focus", () => {
    for (const code of ["Space", "Enter", "KeyL", "ArrowLeft"]) expect(controlTakes(null, code, true)).toBe(false);
  });

  it("press the button the keyboard reached, and still play after a click on it", () => {
    const button = inside("button");
    expect(controlTakes(button, "Space", true)).toBe(true);
    expect(controlTakes(button, "Enter", true)).toBe(true);
    expect(controlTakes(button, "Space", false)).toBe(false);
    expect(controlTakes(button, "KeyL", true)).toBe(false);
    expect(controlTakes(button, "Home", true)).toBe(false);
  });

  it("leave fields and dialogs alone, and the arrows to faders and knobs", () => {
    expect(controlTakes(inside("input"), "Space", false)).toBe(true);
    expect(controlTakes(inside('[role="dialog"]', "button"), "KeyL", false)).toBe(true);
    const fader = inside('[role="slider"]');
    expect(controlTakes(fader, "ArrowRight", true)).toBe(true);
    expect(controlTakes(fader, "Space", true)).toBe(false);
  });

  it("move one bar, first to the start of the one that plays", () => {
    const bars = [{ start: 0 }, { start: 2 }, { start: 4 }];
    expect(barStep(bars, 1, 2.1, 1)).toBe(4);
    expect(barStep(bars, 1, 3, -1)).toBe(2);
    expect(barStep(bars, 1, 2.1, -1)).toBe(0);
    expect(barStep(bars, 2, 5, 1)).toBeNull();
    expect(barStep(bars, 0, 0, -1)).toBe(0);
    expect(barStep(bars, -1, 0, 1)).toBe(2);
    expect(barStep([], -1, 0, 1)).toBeNull();
  });
});
