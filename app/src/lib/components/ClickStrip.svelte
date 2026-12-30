<script lang="ts">
  // The metronome as a strip of the desk: volume and mute like every other
  // one, the beats and the tempo on top. The tempo opens its controls.
  import { app } from "../app.svelte";
  import { desk } from "../desk.svelte";
  import { formatBpm } from "../format";
  import { i18n } from "../i18n/index.svelte";
  import { barBeatAt } from "../timeline";
  import ChannelStrip from "./ChannelStrip.svelte";

  const analysis = $derived(app.song?.project.analysis);
  const m = $derived(app.song?.project.metronome);
  const beat = $derived(
    analysis && (app.transport.playing || app.transport.countingIn)
      ? (barBeatAt(analysis, app.transport.positionSecs)?.beat ?? 0)
      : 0,
  );
</script>

{#if analysis && m}
  <ChannelStrip
    kind="metronome"
    name={i18n.t("click.title")}
    color="var(--stem-click)"
    wide
    meter={false}
    resetDb={-6}
    gainDb={m.gainDb}
    muted={m.muted}
    onchange={(patch) => app.updateMetronome(patch)}
  >
    {#snippet top()}
      <button
        id="tempo-open"
        class="tempo"
        class:open={desk.tempoOpen}
        class:ask={app.typedBpmReminder && !desk.tempoOpen}
        aria-expanded={desk.tempoOpen}
        aria-label={`${i18n.t("tempo.mode")}: ${formatBpm(analysis.bpm)} BPM`}
        title={i18n.t("tempo.open")}
        onclick={() => desk.toggleTempo()}
      >
        <span class="leds" aria-hidden="true">
          {#each Array.from({ length: analysis.beatsPerBar }, (_, i) => i + 1) as b (b)}
            <i class:on={beat === b} class:one={b === 1}></i>
          {/each}
        </span>
        <b class="tabular">{app.analyzing ? "…" : formatBpm(analysis.bpm)}</b>
        <small>{i18n.t("tempo.mode")}</small>
      </button>
    {/snippet}
  </ChannelStrip>
{/if}

<style>
  .tempo {
    width: 74px;
    height: 50px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: space-between;
    padding: 4px 2px 2px;
    border-radius: var(--radius-s);
    border: 1px solid var(--line-strong);
  }
  .tempo:hover {
    background: var(--bg-hover);
  }
  .tempo.open,
  .tempo.ask {
    border-color: var(--accent);
  }
  .leds {
    display: flex;
    justify-content: center;
    gap: 3px;
  }
  .leds i {
    width: 7px;
    height: 4px;
    background: var(--line-strong);
  }
  .leds i.on {
    background: var(--ok);
  }
  .leds i.on.one {
    background: var(--accent);
  }
  b {
    font-size: 15px;
    font-weight: 600;
    line-height: 1;
    color: var(--accent);
  }
  small {
    font-size: var(--fs-label);
    line-height: 1.2;
    color: var(--text-dim);
  }
</style>
