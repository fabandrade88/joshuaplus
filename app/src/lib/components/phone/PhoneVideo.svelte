<script lang="ts">
  // What can be done with a film: join it with the song, watch the result and
  // share it.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { takeVideo } from "../../takeVideo.svelte";

  const percent = $derived(Math.round((app.exportProgress ?? 0) * 100));
  const filmed = $derived(takes.list.find((t) => t.id === takes.filmed?.id && takes.filmed?.songId === app.song?.project.id));
</script>

{#if takeVideo.making}
  <div class="card">
    <p class="tabular">{i18n.t("phone.video.making")} · {percent}%</p>
    <div class="bar" role="progressbar" aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100" aria-label={i18n.t("phone.video.making")}>
      <span style={`width:${percent}%`}></span>
    </div>
    <p class="sub">{i18n.t("phone.keepOpen")}</p>
  </div>
{:else if filmed}
  <div class="card">
    <p>{i18n.t("phone.video.filmed", { name: filmed.name })}</p>
    <p class="sub">{i18n.t("phone.video.what")}</p>
    <button class="action" disabled={!takes.canRecord || app.exportProgress !== null} onclick={() => takeVideo.make(filmed)}>{i18n.t("phone.video.make")}</button>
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
  .bar {
    height: 6px;
    background: var(--line-strong);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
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
