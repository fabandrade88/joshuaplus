import { describe, expect, it } from "vitest";
import { MAX_BOOST_DB, MAX_TAKE_DB, dbToFader, faderToDb, formatBpm, formatDay, formatDb, formatSize, formatTime, peakToMeter, sliderFill } from "./format";

describe("formatTime", () => {
  it("formats minutes, hours and tenths", () => {
    expect(formatTime(0)).toBe("0:00");
    expect(formatTime(65.4)).toBe("1:05");
    expect(formatTime(65.47, true)).toBe("1:05.4");
    expect(formatTime(3725)).toBe("1:02:05");
  });
  it("never shows garbage for hostile values", () => {
    for (const v of [NaN, -5, Infinity, -Infinity]) expect(formatTime(v)).toBe("0:00");
  });
});

describe("fader law", () => {
  it("round-trips across the range", () => {
    for (const db of [-59, -45, -30, -12, -6, 0, 3, 6]) {
      expect(faderToDb(dbToFader(db))).toBeCloseTo(db, 6);
    }
  });
  it("is monotonic and clamped", () => {
    let prev = -Infinity;
    for (let p = 0; p <= 1.0001; p += 0.01) {
      const db = faderToDb(p);
      expect(db).toBeGreaterThanOrEqual(prev);
      prev = db;
    }
    expect(faderToDb(-1)).toBe(-96);
    // The phone's click has a longer way up.
    expect(faderToDb(1, MAX_BOOST_DB)).toBe(12);
    expect([faderToDb(1, MAX_TAKE_DB), dbToFader(0, MAX_TAKE_DB)]).toEqual([30, 0.625]);
    expect(dbToFader(6, MAX_BOOST_DB)).toBeLessThan(1);
    expect(faderToDb(dbToFader(8, MAX_BOOST_DB), MAX_BOOST_DB)).toBeCloseTo(8, 6);
    expect(faderToDb(2)).toBe(6);
    expect(dbToFader(NaN)).toBe(0);
    expect(dbToFader(100)).toBe(1);
  });
  it("puts 0 dB at a comfortable position", () => {
    expect(dbToFader(0)).toBeGreaterThan(0.75);
    expect(dbToFader(0)).toBeLessThan(0.9);
  });
});

describe("display helpers", () => {
  it("formats dB values", () => {
    expect(formatDb(0)).toBe("0.0");
    expect(formatDb(3.04)).toBe("+3.0");
    expect(formatDb(-6.02)).toBe("−6.0");
    expect(formatDb(-100)).toBe("−∞");
  });
  it("maps peaks to meter positions", () => {
    expect(peakToMeter(0)).toBe(0);
    expect(peakToMeter(1)).toBe(1);
    expect(peakToMeter(NaN)).toBe(0);
    expect(peakToMeter(0.5)).toBeCloseTo(1 - 6.02 / 48, 2);
  });
  it("formats BPM", () => {
    expect(formatBpm(120)).toBe("120");
    expect(formatBpm(127.96)).toBe("128");
    expect(formatBpm(NaN)).toBe("–");
  });
  it("formats sizes in the user's language", () => {
    expect(formatSize(379_400_000, "pt-BR")).toBe("379 MB");
    expect(formatSize(1_840_000_000, "pt-BR")).toBe("1,8 GB");
    expect(formatSize(1_840_000_000, "en")).toBe("1.8 GB");
    expect(formatSize(20, "en")).toBe("1 MB");
  });
});

describe("sliderFill", () => {
  it("colours the line from the left, or from the middle for what goes both ways", () => {
    expect(sliderFill(30, 0, 120)).toBe("--from:0%;--pct:25%");
    expect(sliderFill(-3, -6, 6, 0)).toBe("--from:25%;--pct:50%");
    expect(sliderFill(3, -6, 6, 0)).toBe("--from:50%;--pct:75%");
    expect(sliderFill(0, -6, 6, 0)).toBe("--from:50%;--pct:50%");
    expect(sliderFill(1, 0, 0)).toBe("--from:0%;--pct:0%");
  });
});

describe("formatDay", () => {
  const at = (iso: string) => new Date(iso).getTime();
  it("names the year only if it is another one", () => {
    const now = at("2026-12-30T12:00:00");
    expect(formatDay(at("2026-12-24T20:05:00") / 1000, "pt-BR", now)).not.toContain("2026");
    expect(formatDay(at("2025-12-24T20:05:00") / 1000, "pt-BR", now)).toContain("2025");
    expect(formatDay(0, "pt-BR", now)).toBe("");
  });
});
