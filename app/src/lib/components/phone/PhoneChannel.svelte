<script lang="ts" module>
  /** One more setting of a channel, shown when its picture is tapped. */
  export interface Extra {
    label: string;
    text: string;
    value: number;
    min: number;
    max: number;
    /** Working something out takes a while: change it once, on release. */
    slow?: boolean;
    busy?: boolean;
    onchange: (value: number) => void;
  }
</script>

<script lang="ts">
  // One line of the mixer: volume, mute, solo and, behind the picture, what
  // is needed less often.
  import { MAX_DB, dbToFader, faderToDb, formatDb } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import type { StemKind } from "../../types";
  import Icon from "../Icon.svelte";
  import StemIcon from "../StemIcon.svelte";

  let {
    kind,
    name,
    color,
    gainDb,
    muted = false,
    silenced = false,
    max = MAX_DB,
    solo,
    extras = [],
    hint,
    onchange,
  }: {
    kind: StemKind | "metronome" | "take" | "song" | "master";
    name: string;
    color: string;
    gainDb: number;
    muted?: boolean;
    /** Muted by another channel's solo. */
    silenced?: boolean;
    max?: number;
    solo?: { on: boolean; toggle: () => void } | undefined;
    extras?: Extra[];
    /** Shown above the extras. */
    hint?: string;
    onchange: (patch: { gainDb?: number; muted?: boolean }) => void;
  } = $props();

  let open = $state(false);
  const place = $derived(dbToFader(gainDb, max));
  const share = (e: Extra) => ((e.value - e.min) / (e.max - e.min)) * 100;
</script>

<li class:off={muted || silenced} style={`--c:${color}`}>
  <div class="row">
    {#if extras.length > 0}
      <button class="stem" aria-expanded={open} aria-label={`${name} · ${i18n.t("phone.mix.more")}`} onclick={() => (open = !open)}>
        <StemIcon {kind} size={20} /><span class="arrow" class:open><Icon name="back" size={14} /></span>
      </button>
    {:else}
      <span class="stem"><StemIcon {kind} size={20} /></span>
    {/if}
    <div class="level">
      <span class="name"><span class="label">{name}</span><span class="db tabular">{formatDb(gainDb)}</span></span>
      <input
        type="range"
        min="0"
        max="1"
        step="0.005"
        value={place}
        aria-label={`${name} · ${i18n.t("track.volume")}`}
        aria-valuetext={`${formatDb(gainDb)} dB`}
        style={`--fill:${color};--pct:${place * 100}%`}
        oninput={(e) => onchange({ gainDb: faderToDb(Number(e.currentTarget.value), max) })}
      />
    </div>
    {#if kind !== "master"}
      <button class="toggle" class:muted aria-pressed={muted} aria-label={`${name} · ${i18n.t("track.mute")}`} onclick={() => onchange({ muted: !muted })}>M</button>
    {/if}
    {#if solo}
      <button class="toggle" class:solo={solo.on} aria-pressed={solo.on} aria-label={`${name} · ${i18n.t("track.solo")}`} onclick={solo.toggle}>S</button>
    {/if}
  </div>
  {#if open}
    <div class="extras">
      {#if hint}<p>{hint}</p>{/if}
      {#each extras as extra (extra.label)}
        <label>
          <span class="name"><span>{extra.label}</span><span class="db tabular">{extra.busy ? "…" : extra.text}</span></span>
          <input
            type="range"
            min={extra.min}
            max={extra.max}
            step="0.01"
            value={extra.value}
            disabled={extra.busy}
            aria-valuetext={extra.text}
            style={`--fill:${color};--pct:${share(extra)}%`}
            oninput={(e) => !extra.slow && extra.onchange(Number(e.currentTarget.value))}
            onchange={(e) => extra.slow && extra.onchange(Number(e.currentTarget.value))}
          />
        </label>
      {/each}
    </div>
  {/if}
</li>

<style>
  li {
    border-bottom: 1px solid var(--line);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 72px;
    padding: 6px 0;
  }
  .stem {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    flex: none;
    width: 36px;
    min-height: 44px;
    margin-left: -6px;
    color: var(--c);
  }
  .arrow {
    display: grid;
    color: var(--text-dim);
    transform: rotate(-90deg);
  }
  .arrow.open {
    transform: rotate(90deg);
  }
  .level {
    flex: 1;
    min-width: 0;
  }
  .name {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-weight: 500;
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .db {
    flex: none;
    color: var(--text-dim);
    font-size: var(--fs-small);
    font-weight: 400;
  }
  .off .stem,
  .off .level .name {
    opacity: 0.55;
  }
  .toggle {
    flex: none;
    width: 44px;
    height: 44px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--text-dim);
    font-weight: 600;
  }
  .toggle.muted {
    background: var(--danger);
    border-color: var(--danger);
    color: var(--accent-ink);
  }
  .toggle.solo {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  input {
    display: block;
    width: 100%;
  }
  .extras {
    display: grid;
    gap: 12px;
    padding: 2px 0 16px 38px;
  }
  .extras p {
    margin: 0;
    color: var(--text-dim);
    line-height: 1.5;
  }
</style>
