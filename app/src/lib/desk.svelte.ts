// How the song screen is laid out on a computer. Below 1920 px the
// mixer needs the room, so the menu shrinks to its icons and the tempo
// controls wait behind the metronome's strip. What the user opens or closes
// stays that way, whatever the size of the window.

/** From this width on, the six instruments, two inputs and two recordings fit
 *  beside the whole menu and the tempo controls (1903 px). */
export const ROOMY_PX = 1920;

const TEMPO = "joshua.tempoOpen";
const MENU = "joshua.songMenuOpen";

/** What the user chose, or null while they never did. */
export function readChoice(key: string): boolean | null {
  try {
    const stored = localStorage.getItem(key);
    return stored === "1" ? true : stored === "0" ? false : null;
  } catch {
    return null;
  }
}

function writeChoice(key: string, value: boolean): void {
  try {
    localStorage.setItem(key, value ? "1" : "0");
  } catch {
    /* storage unavailable: the choice lasts until the app closes */
  }
}

export class Desk {
  /** Width of the window; `App.svelte` keeps it up to date. */
  width = $state(typeof window === "undefined" ? ROOMY_PX : window.innerWidth);
  private tempo = $state(readChoice(TEMPO));
  private menu = $state(readChoice(MENU));

  /** The tempo controls stand beside the metronome. */
  get tempoOpen(): boolean {
    return this.tempo ?? this.width >= ROOMY_PX;
  }

  /** With a song on the screen, the menu shows its words and not only icons. */
  get menuOpen(): boolean {
    return this.menu ?? this.width >= ROOMY_PX;
  }

  toggleTempo(): void {
    this.tempo = !this.tempoOpen;
    writeChoice(TEMPO, this.tempo);
  }

  /** Opens the menu to show something in it. Not a choice to remember. */
  showMenu(): void {
    this.menu = true;
  }

  toggleMenu(): void {
    this.menu = !this.menuOpen;
    writeChoice(MENU, this.menu);
  }
}

export const desk = new Desk();
