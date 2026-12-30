import { describe, expect, it } from "vitest";
import { isWhole, moveEnd, stepEnd } from "./videoCut";

const WHOLE = { from: 9.7, to: 30.4 };
const BARS = [0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 32];

describe("cutting a video", () => {
  it("goes to the nearest bar, or back to the end of the film", () => {
    expect(moveEnd(WHOLE, "from", 12.9, WHOLE, BARS)).toEqual({ from: 12, to: 30.4 });
    expect(moveEnd(WHOLE, "from", -50, WHOLE, BARS)).toEqual(WHOLE);
    expect(moveEnd(WHOLE, "to", 500, WHOLE, BARS)).toEqual(WHOLE);
    expect(isWhole(moveEnd(WHOLE, "to", 29, WHOLE, BARS), WHOLE)).toBe(false);
  });

  it("stays inside the film and leaves a video, with and without bars", () => {
    const part = { from: 14, to: 20 };
    for (const bars of [BARS, []]) {
      for (const secs of [-1e9, 0, 13, 17, 19.9, 25, 1e9]) {
        for (const end of ["from", "to"] as const) {
          const moved = moveEnd(part, end, secs, WHOLE, bars);
          expect(moved.from).toBeGreaterThanOrEqual(WHOLE.from);
          expect(moved.to).toBeLessThanOrEqual(WHOLE.to);
          expect(moved.to - moved.from).toBeGreaterThanOrEqual(3);
        }
      }
    }
  });

  it("moves by a bar, or by a tenth of a second", () => {
    expect(stepEnd(WHOLE, "from", 1, WHOLE, BARS).from).toBe(10);
    expect(stepEnd(WHOLE, "from", -1, WHOLE, BARS)).toEqual(WHOLE);
    expect(stepEnd({ from: 10, to: 20 }, "from", -1, WHOLE, BARS).from).toBe(9.7);
    expect(stepEnd({ from: 10, to: 14 }, "to", -1, WHOLE, BARS).to).toBe(14); // 2 s would be too short
    expect(stepEnd({ from: 10, to: 20 }, "to", 1, WHOLE, []).to).toBeCloseTo(20.1);
  });

  it("leaves a film that is shorter than a video as it is", () => {
    const short = { from: 5, to: 6.5 };
    for (const bars of [BARS, []]) expect(moveEnd(short, "from", 6, short, bars)).toEqual(short);
  });
});
