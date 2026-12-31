// Which kind of file "Export audio" makes: the user's last choice.
import type { MixFormat } from "./types";

const KEY = "joshua.export.format";

export const MIX_FORMATS: MixFormat[] = ["wav", "m4a"];

class ExportFormat {
  chosen = $state<MixFormat>(stored());

  choose(format: MixFormat): void {
    this.chosen = format;
    try {
      localStorage.setItem(KEY, format);
    } catch {
      // Remembering the choice is a convenience only.
    }
  }
}

function stored(): MixFormat {
  try {
    return localStorage.getItem(KEY) === "m4a" ? "m4a" : "wav";
  } catch {
    return "wav";
  }
}

export const exportFormat = new ExportFormat();
