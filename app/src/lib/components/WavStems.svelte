<script lang="ts">
  // Offers to convert instruments that are still stored as WAV to FLAC.
  // Shows nothing when there are none.
  import { app } from "../app.svelte";
  import { formatSize } from "../format";
  import { i18n } from "../i18n/index.svelte";

  let { action = "btn small" }: { action?: string } = $props();

  // Songs that come, go or change can change the answer.
  $effect(() => {
    if (app.songs) void app.refreshWavStems();
  });

  const percent = $derived(app.converting ? (100 * app.converting.done) / Math.max(1, app.converting.total) : 0);
</script>

{#if app.converting}
  <div class="old">
    <p class="tabular">{i18n.t("stems.converting", app.converting)}</p>
    <div class="bar" role="progressbar" aria-valuenow={Math.round(percent)} aria-valuemin="0" aria-valuemax="100" aria-label={i18n.t("stems.convertTitle")}>
      <span style={`width:${percent}%`}></span>
    </div>
  </div>
{:else if app.wavStems.songs > 0}
  <div class="old">
    <p class="tabular">{i18n.t("stems.old", { n: app.wavStems.songs, size: formatSize(app.wavStems.bytes, i18n.locale) })}</p>
    <button class={action} onclick={() => app.convertWavStems()}>{i18n.t("stems.convert")}</button>
  </div>
{/if}

<style>
  .old {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .bar {
    flex-basis: 100%;
    height: 4px;
    background: var(--line-strong);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .plain {
    min-height: 44px;
    padding: 0 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--accent);
    font-weight: 600;
  }
</style>
