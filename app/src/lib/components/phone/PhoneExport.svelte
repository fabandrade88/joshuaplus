<script lang="ts" module>
  /** The file that was exported last, also after the panel was closed, and
   *  what the song sounded like then. */
  let exported = $state<{ mix: string; path: string } | null>(null);
  let withClick = $state(false);
</script>

<script lang="ts">
  // Exports what the mixer plays to a file and hands it to the system's share
  // sheet: the panel behind the button in the title line. The file stays in
  // the library's Exports folder.
  import { onDestroy } from "svelte";
  import { app } from "../../app.svelte";
  import { MIX_FORMATS, exportFormat } from "../../exportFormat.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { practice } from "../../practice.svelte";
  import { takeVideo } from "../../takeVideo.svelte";
  import { videoEditor } from "../../videoEditor.svelte";

  let { songId }: { songId: string } = $props();

  let onScreen = true;
  onDestroy(() => (onScreen = false));

  /** Everything that changes the file. */
  const mix = $derived.by(() => {
    const p = app.song?.project;
    const click = withClick && [p?.metronome, p?.analysis];
    return JSON.stringify([songId, exportFormat.chosen, p?.tracks, p?.takes, takes.active?.shiftMs, p?.songGainDb, p?.songMuted, p?.masterGainDb, click]);
  });
  const ready = $derived(exported?.mix === mix ? exported.path : null);
  const done = $derived(i18n.t(app.info?.privateLibrary ? "phone.export.temporary" : "phone.export.done"));
  /** The recording that plays, if it was filmed. */
  const filmed = $derived(takes.active?.filmBytes != null ? takes.active : undefined);
  const percent = $derived(Math.round((app.exportProgress ?? 0) * 100));

  async function start(): Promise<void> {
    const id = songId;
    const now = mix;
    const path = await app.exportMix(withClick, exportFormat.chosen);
    if (!path) return;
    exported = { mix: now, path };
    // The user may have moved on to something else.
    if (onScreen && id === songId) await app.shareExport(path);
    else app.notify(done);
  }
</script>

<div class="panel">
  {#if app.exportProgress !== null && !takeVideo.making}
    <p class="tabular">{i18n.t("export.running")} · {percent}%</p>
    <div class="bar" role="progressbar" aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100" aria-label={i18n.t("export.running")}>
      <span style={`width:${percent}%`}></span>
    </div>
    <p class="sub">{i18n.t("phone.keepOpen")}</p>
  {:else}
    {#if ready}
      {@const path = ready}
      <section>
        <p>{done}</p>
        <button class="action" onclick={() => app.shareExport(path)}>{i18n.t("phone.export.share")}</button>
      </section>
    {/if}
    <p>{i18n.t("phone.export.what")}</p>
    {#if practice.on}<p>{i18n.t("phone.speed.recordings")}</p>{/if}
    <div class="formats" role="radiogroup" aria-label={i18n.t("export.format")}>
      {#each MIX_FORMATS as f (f)}
        <button role="radio" aria-checked={exportFormat.chosen === f} onclick={() => exportFormat.choose(f)}>
          <strong>{i18n.t(`export.format.${f}`)}</strong>
          <span class="sub">{i18n.t(`export.format.${f}Note`)}</span>
        </button>
      {/each}
    </div>
    <label>
      <span>{i18n.t("phone.export.click")}</span>
      <input class="switch" type="checkbox" bind:checked={withClick} />
    </label>
    <button class={ready ? "plain" : "action"} disabled={app.loadingId !== null || app.songHeld || takeVideo.making !== null} onclick={start}>{i18n.t(ready ? "phone.export.again" : "phone.export.title")}</button>
    {#if filmed}
      <button class="plain" disabled={!takes.canRecord || takeVideo.making !== null} onclick={() => videoEditor.open(filmed)}>{i18n.t("phone.video.make")}</button>
    {/if}
  {/if}
</div>

<style>
  .panel {
    display: grid;
    gap: 14px;
    padding: 4px 16px 20px;
  }
  section {
    display: grid;
    gap: 10px;
    padding-bottom: 16px;
    border-bottom: 1px solid var(--line-strong);
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .sub {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .formats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 8px;
  }
  .formats button {
    display: grid;
    align-content: start;
    gap: 4px;
    min-height: 52px;
    padding: 10px 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    text-align: left;
    line-height: 1.35;
  }
  .formats [aria-checked="true"] {
    border-color: var(--accent);
  }
  .formats [aria-checked="true"] strong {
    color: var(--accent-strong);
  }
  label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 48px;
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
  button:disabled {
    opacity: 0.4;
  }
</style>
