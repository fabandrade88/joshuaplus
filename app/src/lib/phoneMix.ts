// The settings of a channel that the phone's mixer keeps in panels.
import { app } from "./app.svelte";
import { i18n } from "./i18n/index.svelte";
import type { TakeSettings, TrackSettings } from "./types";

/** One setting with a slider. */
export interface Extra {
  label: string;
  text: string;
  value: number;
  min: number;
  max: number;
  onchange: (value: number) => void;
}

/** Closer to the middle than this is the middle. */
const CENTRE = 0.04;

export function panText(pan: number): string {
  const n = Math.round(Math.abs(pan) * 100);
  return n < 1 ? i18n.t("phone.pan.middle") : i18n.t(pan < 0 ? "phone.pan.left" : "phone.pan.right", { n });
}

export function panExtra(label: string, pan: number, onchange: (pan: number) => void): Extra {
  return { label, text: panText(pan), value: pan, min: -1, max: 1, onchange: (v) => onchange(Math.abs(v) < CENTRE ? 0 : v) };
}

/** A recording begins as it was played; each of these is the musician's choice.
 * The phone app cannot match the tone of a take. One that was matched before
 * that changed keeps its settings, so that they can be turned off. */
export function takeExtras(take: TakeSettings): Extra[] {
  const amount = (label: string, value: number, onchange: (v: number) => void): Extra => ({
    label, text: `${Math.round(value * 100)}%`, value, min: 0, max: 1, onchange,
  });
  const extras = [
    amount(i18n.t("phone.takes.room"), take.room ?? 0, (room) => void app.updateTake(take.id, { room })),
    panExtra(i18n.t("phone.pan.title"), take.pan, (pan) => void app.updateTake(take.id, { pan })),
  ];
  if (take.toneEq?.some((gain) => gain !== 0)) {
    extras.push(
      amount(i18n.t("track.tone"), take.tone ?? 0, (tone) => void app.updateTake(take.id, { tone })),
      amount(i18n.t("track.body"), take.body ?? 0, (body) => void app.updateTake(take.id, { body })),
    );
  }
  return extras;
}

/** Instruments that were silent before they were heard alone. */
const silenced = new Set<string>();
const idOf = (track: TrackSettings) => `${app.song?.project.id}/${track.file}`;

/** Hears only this instrument, also if it is silenced; afterwards it is silent
 * again. */
export function hearOnly(index: number, solo: boolean): void {
  const track = app.song?.project.tracks[index];
  if (!track) return;
  const id = idOf(track);
  if (solo && track.muted) silenced.add(id);
  const muted = solo ? false : silenced.delete(id) || track.muted;
  void app.updateTrack(index, { solo, muted });
}

/** A silence that the user sets now is the one that counts. */
export function silence(index: number, muted: boolean): void {
  const track = app.song?.project.tracks[index];
  if (track) silenced.delete(idOf(track));
  void app.updateTrack(index, { muted });
}
