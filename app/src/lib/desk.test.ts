import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Desk, readChoice, ROOMY_PX } from "./desk.svelte";

describe("layout of the song screen on a computer", () => {
  let stored: Record<string, string>;
  beforeEach(() => {
    stored = {};
    vi.stubGlobal("localStorage", { getItem: (k: string) => stored[k] ?? null, setItem: (k: string, v: string) => (stored[k] = v) });
  });
  afterEach(() => vi.unstubAllGlobals());

  const at = (width: number): Desk => Object.assign(new Desk(), { width });

  it("opens the menu and the tempo only where everything fits", () => {
    expect([at(ROOMY_PX).menuOpen, at(ROOMY_PX).tempoOpen]).toEqual([true, true]);
    expect([at(1440).menuOpen, at(1440).tempoOpen]).toEqual([false, false]);
  });

  it("keeps what the user chose, at any width and the next time", () => {
    const desk = at(1440);
    desk.toggleTempo();
    expect(desk.tempoOpen).toBe(true);
    expect(at(1100).tempoOpen).toBe(true);
    desk.toggleMenu();
    desk.toggleMenu();
    expect(at(2400).menuOpen).toBe(false);
  });

  it("does not remember a menu that opened to show something", () => {
    const desk = at(1440);
    desk.showMenu();
    expect(desk.menuOpen).toBe(true);
    expect(at(1440).menuOpen).toBe(false);
  });

  it("tells no choice from a choice", () => {
    expect(readChoice("x")).toBeNull();
    stored["x"] = "0";
    expect(readChoice("x")).toBe(false);
  });
});
