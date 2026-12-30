/** `m:ss.t` (or `h:mm:ss`) for a position in seconds. */
export function formatTime(secs: number, tenths = false): string {
  if (!Number.isFinite(secs) || secs < 0) secs = 0;
  const total = tenths ? Math.floor(secs * 10) / 10 : Math.floor(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = tenths ? s.toFixed(1).padStart(4, "0") : String(Math.floor(s)).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export const MIN_DB = -60;
export const MAX_DB = 6;
/** The phone's click goes further: a loud record leaves it little room. */
export const MAX_BOOST_DB = 12;
/** A take has headroom for its hits, and can still become as loud as the whole record. */
export const MAX_TAKE_DB = 30;

/**
 * Fader law: slider position `0..1` ↔ dB. The upper 75 % of travel covers
 * −30…+6 dB (where musicians actually mix); the rest fades to silence.
 * `max` replaces the +6 dB.
 */
export function faderToDb(pos: number, max = MAX_DB): number {
  const p = Math.min(1, Math.max(0, pos));
  if (p <= 0) return -96;
  if (p >= 0.25) return -30 + ((p - 0.25) / 0.75) * (max + 30);
  return MIN_DB + (p / 0.25) * (-30 - MIN_DB);
}

export function dbToFader(db: number, max = MAX_DB): number {
  if (!Number.isFinite(db) || db <= MIN_DB) return 0;
  if (db >= max) return 1;
  if (db >= -30) return 0.25 + ((db + 30) / (max + 30)) * 0.75;
  return ((db - MIN_DB) / (-30 - MIN_DB)) * 0.25;
}

export function formatDb(db: number): string {
  if (!Number.isFinite(db) || db <= MIN_DB) return "−∞";
  const r = Math.round(db * 10) / 10;
  return `${r > 0 ? "+" : r < 0 ? "−" : ""}${Math.abs(r).toFixed(1)}`;
}

/** Linear peak (0..1) → meter fill (0..1) on a −48…0 dB scale. */
export function peakToMeter(peak: number): number {
  if (!(peak > 0)) return 0;
  const db = 20 * Math.log10(peak);
  return Math.min(1, Math.max(0, (db + 48) / 48));
}

/** "379 MB", "1.8 GB" (decimal units, as phones count them). */
export function formatSize(bytes: number, locale: string): string {
  const gb = bytes >= 1e9;
  const digits = gb ? 1 : 0;
  const n = new Intl.NumberFormat(locale, { minimumFractionDigits: digits, maximumFractionDigits: digits });
  return `${n.format(gb ? bytes / 1e9 : Math.max(1, bytes / 1e6))} ${gb ? "GB" : "MB"}`;
}

/** "30 Dec 2026, 14:05" in the user's language; empty for an unknown date. */
export function formatDate(unixSecs: number, locale: string): string {
  if (!(unixSecs > 0)) return "";
  return new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" }).format(unixSecs * 1000);
}

export function formatBpm(bpm: number): string {
  return Number.isFinite(bpm) ? (Math.round(bpm * 10) / 10).toString() : "–";
}

/** The same in a short line: the year only if it is another one. */
export function formatDay(unixSecs: number, locale: string, now = Date.now()): string {
  if (!(unixSecs > 0)) return "";
  const date = new Date(unixSecs * 1000);
  const year = date.getFullYear() === new Date(now).getFullYear() ? undefined : "numeric";
  return new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year, hour: "2-digit", minute: "2-digit" }).format(date);
}

/** The coloured part of a slider's line, as its style. It begins at `origin`:
 * a setting that goes both ways is coloured from the middle. */
export function sliderFill(value: number, min: number, max: number, origin = min): string {
  const place = (v: number) => (max > min ? ((v - min) / (max - min)) * 100 : 0);
  const [a, b] = [place(origin), place(value)];
  return `--from:${Math.min(a, b)}%;--pct:${Math.max(a, b)}%`;
}
