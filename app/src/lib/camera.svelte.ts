// The camera screen of the phone app. The picture itself is not here: the
// system draws it behind this page, which is transparent meanwhile.
import { api, isApiError } from "./api";
import type { MessageKey } from "./i18n/en";
import { i18n } from "./i18n/index.svelte";
import type { CameraView } from "./types";

const PROBLEMS: Record<string, MessageKey> = {
  camera_denied: "phone.camera.denied",
  no_camera: "phone.camera.none",
};

class Camera {
  /** The screen is open. */
  showing = $state(false);
  /** The camera that delivers a picture; `null` while it opens. */
  view = $state<CameraView | null>(null);
  problem = $state<string | null>(null);
  /** A musician looks at the screen while playing. */
  private front = true;

  /** Call it once, when the phone app starts: the system may have reloaded
   *  this page while the camera was open. */
  async init(): Promise<void> {
    await api.closeCamera().catch(() => undefined);
  }

  async show(): Promise<void> {
    this.showing = true;
    await this.open(this.front);
  }

  async flip(): Promise<void> {
    if (this.view?.canFlip) await this.open(!this.view.front);
  }

  async retry(): Promise<void> {
    await this.open(this.front);
  }

  private async open(front: boolean): Promise<void> {
    this.view = null;
    this.problem = null;
    try {
      const view = await api.openCamera(front);
      if (!this.showing) return void (await api.closeCamera()); // closed meanwhile
      this.view = view;
      this.front = view.front;
    } catch (e) {
        this.problem = i18n.t(PROBLEMS[isApiError(e) ? e.code : ""] ?? "phone.camera.failed");
    }
  }

  async hide(): Promise<void> {
    if (!this.showing) return;
    this.showing = false;
    // While it opens, `open` closes it again.
    if (this.view) await api.closeCamera().catch(() => undefined);
    this.view = null;
    this.problem = null;
  }
}

export const camera = new Camera();
