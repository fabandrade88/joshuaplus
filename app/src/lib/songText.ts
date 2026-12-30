// The line below a song's title in the phone's lists.
import { app } from "./app.svelte";
import { formatBpm, formatTime } from "./format";
import type { MessageKey } from "./i18n/en";
import { i18n } from "./i18n/index.svelte";
import type { JobUpdate, SongSummary } from "./types";

export function jobText(job: JobUpdate): string {
  if (job.status === "failed") return i18n.error(job.error?.code);
  if (job.status === "cancelled") return i18n.t("jobs.cancelled");
  if (job.status === "done") return i18n.t("jobs.done");
  if (!job.stage || job.status === "queued") return i18n.t("jobs.queued");
  const stage = i18n.t(`stage.${job.stage}` as MessageKey);
  return job.stage === "separating" ? `${stage} · ${Math.round(job.progress * 100)}%` : stage;
}

/** What is going on with the song, or what it is. */
export function songText(song: SongSummary, separation: JobUpdate | undefined): string {
  if (app.loadingId === song.id) return i18n.t("song.loading");
  if (separation) return jobText(separation);
  if (app.isAwaitingEngine(song.id)) return i18n.t("jobs.queued");
  return [song.artist, formatTime(song.durationSecs), `${formatBpm(song.bpm)} BPM`].filter(Boolean).join(" · ");
}
