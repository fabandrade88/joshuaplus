// Videos of the phone app: a take that was filmed, joined with the mix of
// the song. The file stays in the library's Exports folder.
import { confirm } from "@tauri-apps/plugin-dialog";
import { api, isApiError } from "./api";
import { app } from "./app.svelte";
import { i18n } from "./i18n/index.svelte";
import { takes } from "./phoneTakes.svelte";
import { songScreen } from "./songScreen.svelte";
import type { TakeEntry, VideoEdit } from "./types";

/** The user knows that they cancelled. */
function unlessCancelled(e: unknown): null {
  if (isApiError(e) && e.code === "cancelled") return null;
  throw e;
}

class TakeVideo {
  /** The take whose video is being made. */
  making = $state<string | null>(null);
  /** The video that was made last. */
  private made = $state<{ songId: string; path: string } | null>(null);

  /** The finished video of the open song. */
  get ready(): string | null {
    return this.made?.songId === app.song?.project.id ? (this.made?.path ?? null) : null;
  }

  /** Says whether there is a video now. */
  async make(take: TakeEntry, edit: VideoEdit): Promise<boolean> {
    if (this.making || app.exportProgress !== null || !(await takes.use(take))) return false;
    const songId = app.song?.project.id;
    if (!songId) return false;
    this.made = null;
    this.making = take.id;
    songScreen.part = "takes"; // where its progress and the video are shown
    app.exportProgress = 0;
    const path = await app.guard(() => api.exportTakeVideo(take.id, edit).catch(unlessCancelled));
    app.exportProgress = null;
    this.making = null;
    if (!path) return false;
    this.made = { songId, path };
    takes.filmed = null;
    return true;
  }

  async cancel(): Promise<void> {
    await app.guard(() => api.cancelTakeVideo());
  }

  async watch(): Promise<void> {
    const path = this.ready;
    if (path) await app.guard(() => api.watchExport(path));
  }

  async share(): Promise<void> {
    if (this.ready) await app.shareExport(this.ready);
  }

  /** Deletes the film of a take; its sound stays. */
  async remove(take: TakeEntry): Promise<void> {
    const sure = await confirm(i18n.t("phone.video.deleteConfirm", { name: take.name }), {
      kind: "warning",
      okLabel: i18n.t("phone.takes.delete"),
      cancelLabel: i18n.t("common.cancel"),
    });
    if (!sure) return;
    if (takes.filmed?.id === take.id) takes.filmed = null;
    await app.guard(() => api.removeTakeFilm(take.id));
    await takes.refresh();
  }
}

export const takeVideo = new TakeVideo();
