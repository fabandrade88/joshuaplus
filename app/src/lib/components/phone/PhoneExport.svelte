<script lang="ts" module>
  /** The file that was exported last, also after the song was closed. */
  let exported = $state<{ songId: string; path: string } | null>(null);
</script>

<script lang="ts">
  // Exports what the mixer plays to a file and hands it to the system's share
  // sheet. The file stays in the library's Exports folder.
  import { onDestroy } from "svelte";
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { practice } from "../../practice.svelte";
  import { takeVideo } from "../../takeVideo.svelte";
  import Icon from "../Icon.svelte";

  let { songId }: { songId: string } = $props();

  let choosing = $state(false);
  let withClick = $state(false);
  let onScreen = true;
  onDestroy(() => (onScreen = false));

  const ready = $derived(exported?.songId === songId ? exported.path : null);
  const percent = $derived(Math.round((app.exportProgress ?? 0) * 100));

  async function start(): Promise<void> {
    choosing = false;
    const id = songId;
    const path = await app.exportMix(withClick);
    if (!path) return;
    exported = { songId: id, path };
    // The user may have moved on to something else.
    if (onScreen && id === songId) await app.shareExport(path);
  }
</script>

{#if app.exportProgress !== null && !takeVideo.making}
  <section class="card">
    <p class="tabular">{i18n.t("export.running")} · {percent}%</p>
    <div class="bar" role="progressbar" aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100" aria-label={i18n.t("export.running")}>
      <span style={`width:${percent}%`}></span>
    </div>
    <p class="sub">{i18n.t("phone.keepOpen")}</p>
  </section>
{:else if choosing}
  <section class="card" aria-labelledby="export-title">
    <h2 id="export-title">{i18n.t("export.audio")}</h2>
    <p>{i18n.t("phone.export.what")}</p>
    {#if practice.on}<p>{i18n.t("phone.speed.recordings")}</p>{/if}
    <label>
      <input type="checkbox" bind:checked={withClick} />
      <span>{i18n.t("phone.export.click")}</span>
    </label>
    <div class="buttons">
      <button data-back class="plain" onclick={() => (choosing = false)}>{i18n.t("common.cancel")}</button>
      <button class="action" onclick={start}>{i18n.t("export.start")}</button>
    </div>
  </section>
{:else}
  {#if ready}
    {@const path = ready}
    <section class="card">
      <p>{i18n.t(app.info?.privateLibrary ? "phone.export.temporary" : "phone.export.done")}</p>
      <button class="action" onclick={() => app.shareExport(path)}>{i18n.t("phone.export.share")}</button>
    </section>
  {/if}
  <button class="open" disabled={app.loadingId !== null || app.songHeld || takeVideo.making !== null} onclick={() => (choosing = true)}>
    <Icon name="export" size={18} />{i18n.t("export.audio")}
  </button>
{/if}

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 12px 0 8px;
    padding: 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
  }
  h2 {
    margin: 0;
    font-size: var(--fs-body);
    font-weight: 600;
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .sub {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  label {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
  }
  input {
    flex: none;
    width: 22px;
    height: 22px;
    accent-color: var(--accent);
  }
  .buttons {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .plain,
  .action {
    min-height: 48px;
    padding: 8px 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    font-weight: 600;
  }
  .action {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--accent-ink);
  }
  .action:active {
    background: var(--accent-strong);
  }
  .bar {
    height: 4px;
    background: var(--line-strong);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .open {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    margin-top: 8px;
  }
  .open:disabled {
    opacity: 0.4;
  }
</style>
