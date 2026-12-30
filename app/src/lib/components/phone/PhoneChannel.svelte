<script lang="ts">
  // One line of the mixer: volume, silence, and either hearing only this one
  // or a panel with more.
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
    settings,
    onchange,
  }: {
    kind: StemKind | "metronome" | "take" | "song" | "master";
    name: string;
    color: string;
    gainDb: number;
    muted?: boolean;
    /** Not heard because of something else, such as another channel's solo. */
    silenced?: boolean;
    max?: number;
    solo?: { on: boolean; toggle: () => void } | undefined;
    /** A panel of this channel. */
    settings?: { label: string; open: () => void };
    onchange: (patch: { gainDb?: number; muted?: boolean }) => void;
  } = $props();

  const place = $derived(dbToFader(gainDb, max));
  /** At its own level a channel needs no number. */
  const level = $derived(Math.abs(gainDb) < 0.05 ? "" : `${formatDb(gainDb)} dB`);
</script>

<li class:off={muted || silenced} style={`--c:${color}`}>
  <span class="stem"><StemIcon {kind} size={20} /></span>
  <div class="level">
    <span class="name"><span class="label">{name}</span><span class="db tabular">{level}</span></span>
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
    <button class:muted aria-pressed={muted} aria-label={`${name} · ${i18n.t("track.mute")}`} onclick={() => onchange({ muted: !muted })}>
      <Icon name={muted ? "muted" : "volume"} size={22} />
    </button>
  {/if}
  {#if solo}
    <button class:solo={solo.on} aria-pressed={solo.on} aria-label={i18n.t("phone.solo.hear", { name })} onclick={solo.toggle}>{i18n.t("phone.solo.only")}</button>
  {:else if settings}
    <button aria-label={settings.label} onclick={settings.open}><Icon name="settings" size={20} /></button>
  {/if}
</li>

<style>
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 64px;
    padding: 4px 0 2px;
    border-bottom: 1px solid var(--line);
  }
  .stem {
    display: grid;
    flex: none;
    width: 24px;
    margin-right: 4px;
    color: var(--c);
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
    line-height: 1.2;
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
  .off input {
    opacity: 0.45;
  }
  .off .name {
    color: var(--text-dim);
  }
  button {
    display: grid;
    place-items: center;
    flex: none;
    min-width: 48px;
    height: 48px;
    padding: 0 5px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--text-dim);
    font-weight: 600;
  }
  button.muted {
    background: var(--text);
    border-color: var(--text);
    color: var(--bg);
  }
  button.solo {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  input {
    display: block;
    width: 100%;
    margin-top: -4px;
  }
</style>
