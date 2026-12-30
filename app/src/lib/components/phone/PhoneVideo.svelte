<script lang="ts">
  // What can be done with a film: make a video of it with the song, watch the
  // result and share it.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { takeVideo } from "../../takeVideo.svelte";
  import { videoEditor } from "../../videoEditor.svelte";
  import VideoProgress from "./VideoProgress.svelte";

  const filmed = $derived(takes.list.find((t) => t.id === takes.filmed?.id && takes.filmed?.songId === app.song?.project.id));
</script>

{#if takeVideo.making}
  <div class="card">
    <VideoProgress />
  </div>
{:else if filmed}
  <div class="card">
    <p>{i18n.t("phone.video.filmed", { name: filmed.name })}</p>
    <p class="sub">{i18n.t("phone.video.what")}</p>
    <button class="action" disabled={!takes.canRecord || app.exportProgress !== null} onclick={() => videoEditor.open(filmed)}>{i18n.t("phone.video.make")}</button>
  </div>
{:else if takeVideo.ready}
  <div class="card">
    <p>{i18n.t(app.info?.privateLibrary ? "phone.video.temporary" : "phone.video.ready")}</p>
    <div class="buttons">
      <button class="plain" onclick={() => takeVideo.watch()}>{i18n.t("phone.video.watch")}</button>
      <button class="action" onclick={() => takeVideo.share()}>{i18n.t("phone.export.share")}</button>
    </div>
  </div>
{/if}

<style>
  .card {
    display: grid;
    gap: 10px;
    margin: 4px 0 12px;
    padding: 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .sub {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .buttons {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  button {
    min-height: 48px;
    padding: 8px 12px;
    border-radius: var(--radius);
    font-weight: 600;
  }
  .plain {
    border: 1px solid var(--line-strong);
  }
  .action {
    background: var(--accent);
    color: var(--accent-ink);
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
