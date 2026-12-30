<script lang="ts">
  // The part of the app that a card of the guide talks about, drawn as it
  // looks there. What to touch has a frame, the rest stands back.
  import type { Picture } from "../../help/phone";
  import { i18n } from "../../i18n/index.svelte";
  import { SONG_PARTS } from "../../songScreen.svelte";
  import { STEM_COLORS } from "../../stems";
  import Icon from "../Icon.svelte";
  import StemIcon from "../StemIcon.svelte";

  let { picture: p }: { picture: Picture } = $props();

  const TABS = { mix: "phone.mix.instruments", practice: "phone.practice.title", takes: "phone.record.title" } as const;
  const VOCALS = { kind: "vocals", color: STEM_COLORS.vocals, level: 72 } as const;
  const DRUMS = { kind: "drums", color: STEM_COLORS.drums, level: 64 } as const;
  const BASS = { kind: "bass", color: STEM_COLORS.bass, level: 80 } as const;
  const CLICK = { kind: "metronome", color: STEM_COLORS.metronome, level: 60 } as const;
  const TAKE = { kind: "take", color: "var(--accent)", level: 58 } as const;
  const SONG = { kind: "song", color: "var(--text)", level: 80 } as const;
  /** Lines of the mixer; the second one is the one to touch, among the takes the first. */
  const channels = $derived(p.tab === "takes" ? [TAKE, SONG] : p.kind === "mixer" && p.lit === "gear" ? [BASS, CLICK] : [VOCALS, DRUMS, BASS]);
  const touched = $derived(p.tab === "takes" ? 0 : 1);
  /** Shapes of the video formats, in pixels. */
  const SHAPES = [
    ["9:16", 36, 64],
    ["4:5", 46, 58],
    ["1:1", 54, 54],
    ["16:9", 72, 41],
  ] as const;
</script>

{#snippet controls(lit?: "record" | "video")}
  <div class="controls">
    <span class:back={lit}><Icon name="toStart" size={24} /></span>
    <span class="play" class:back={lit}><Icon name="play" size={26} fill /></span>
    <span class="record" class:lit={lit === "record"} class:back={lit === "video"}><Icon name="record" size={28} fill /></span>
    <span class:lit={lit === "video"} class:back={lit === "record"}><Icon name="video" size={26} /></span>
  </div>
{/snippet}

<div class="scene" aria-hidden="true">
  {#if p.tab}
    <div class="tabs">
      {#each SONG_PARTS as part (part)}<span class:on={part === p.tab}>{i18n.t(TABS[part])}</span>{/each}
    </div>
  {/if}
  {#if p.kind === "button"}
    <span class="button" class:second={p.second}>{#if p.icon}<Icon name={p.icon} size={20} />{/if}{i18n.t(p.label, p.values)}</span>
  {:else if p.kind === "icon"}
    <span class="big"><Icon name={p.icon} size={64} /></span>
  {:else if p.kind === "files"}
    <div class="files">
      {#each ["MP3", "M4A", "WAV", "FLAC"] as type (type)}<span>{type}</span>{/each}
    </div>
  {:else if p.kind === "song" || p.kind === "working"}
    <div class="song" class:lit={p.kind === "song" && p.lit === "song"}>
      <span class="art"><Icon name="music" size={22} /></span>
      <span class="words">
        <span class="word long"></span><span class="word"></span>
        {#if p.kind === "working"}<span class="progress"><span></span></span>{/if}
      </span>
      {#if p.kind === "song" && p.lit === "separate"}<span class="separate lit">{i18n.t("phone.separate")}</span>{/if}
    </div>
  {:else if p.kind === "title"}
    <div class="title">
      <span class="back"><Icon name="back" size={22} /></span>
      <span class="words back"><span class="word long"></span><span class="word"></span></span>
      <span class="icon" class:lit={p.lit === "share"} class:back={p.lit !== "share"}><Icon name="export" size={22} /></span>
      <span class="icon" class:lit={p.lit === "more"} class:back={p.lit !== "more"}><Icon name="more" size={24} /></span>
    </div>
  {:else if p.kind === "mixer"}
    {#each channels as c, i (c.kind)}
      {@const here = i === touched}
      {@const muted = p.lit === "buttons" && here}
      <div class="channel" style={`--c:${c.color};--level:${c.level}%`}>
        <span class="stem"><StemIcon kind={c.kind} size={20} /></span>
        <span class="level" class:back={p.lit !== "level"} class:chosen={p.lit === "level" && here}><span></span></span>
        <span class="keys" class:lit={muted} class:back={p.lit === "level" || (p.lit === "gear" && !here)}>
          <span class:muted class:back={p.lit === "gear" && here}><Icon name={muted ? "muted" : "volume"} size={18} /></span>
          {#if c.kind === "metronome"}
            <span class="lit"><Icon name="settings" size={18} /></span>
          {:else if p.tab !== "takes"}
            <span>{i18n.t("phone.solo.only")}</span>
          {/if}
        </span>
      </div>
    {/each}
  {:else if p.kind === "speed"}
    <div class="speed" style="--c:var(--line-strong);--level:20%">
      <span>{i18n.t("phone.speed.speed")}</span><strong>70%</strong>
      <span class="level chosen"><span></span></span>
    </div>
  {:else if p.kind === "line"}
    <div class="line lit">
      <span>{i18n.t(p.label)}</span><span class="value">{p.value}</span>
      <span class="arrow"><Icon name="back" size={16} /></span>
    </div>
  {:else if p.kind === "switches"}
    {#each p.labels as label (label)}
      <div class="line"><span>{i18n.t(label)}</span><span class="switch"></span></div>
    {/each}
  {:else if p.kind === "active"}
    <div class="chips">
      {#each ["70%", i18n.t("phone.active.only", { names: i18n.t("stem.vocals") })] as text (text)}
        <span>{text}<Icon name="close" size={14} /></span>
      {/each}
    </div>
    <div class="back">{@render controls()}</div>
  {:else if p.kind === "bars"}
    <div class="bars">
      {#each Array.from({ length: 12 }, (_, i) => i + 1) as bar (bar)}
        <span class:part={bar >= 5 && bar <= 8} class:lit={bar === 5 || bar === 8}>{bar}</span>
      {/each}
    </div>
  {:else if p.kind === "controls"}
    {@render controls(p.lit)}
  {:else if p.kind === "takes"}
    {#each [1, 2] as take (take)}
      <div class="take" class:active={take === 1}>
        <span class="mark" class:lit={p.lit === "play" && take === 2} class:back={p.lit !== "play"}><Icon name={take === 1 ? "pause" : "play"} size={18} fill /></span>
        <span class="words"><span class="word long"></span><span class="word"></span></span>
        <span class="icon" class:lit={p.lit === "more" && take === 1} class:back={p.lit !== "more"}><Icon name="more" size={22} /></span>
      </div>
    {/each}
  {:else if p.kind === "formats"}
    <div class="formats">
      {#each SHAPES as [name, width, height] (name)}
        <span><span class="shape" class:lit={name === "9:16"} style={`width:${width}px;height:${height}px`}></span>{name}</span>
      {/each}
    </div>
  {:else if p.kind === "order"}
    {#each [1, 2, 3] as place (place)}
      <div class="ordered" class:lifted={place === 2}>
        <span>{place}</span><span class="word long"></span><span class="grip" class:lit={place === 2}><Icon name="grip" size={20} /></span>
      </div>
    {/each}
  {/if}
</div>

<style>
  .scene {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 10px;
    width: 100%;
    max-width: 340px;
    margin: 0 auto;
    font-size: var(--fs-emph);
  }
  .lit {
    outline: 2px solid var(--accent);
    outline-offset: 4px;
    border-radius: var(--radius);
  }
  .back {
    opacity: 0.35;
  }
  /* The parts of a song's screen, as wide as their words, on any phone. */
  .tabs {
    display: flex;
    margin-bottom: 8px;
    border-bottom: 1px solid var(--line-strong);
    color: var(--text-faint);
    font-size: min(var(--fs-small), 3.3vw);
    white-space: nowrap;
  }
  .tabs span {
    flex: 1 1 auto;
    padding: 2px 4px 6px;
    border-bottom: 2px solid transparent;
    text-align: center;
  }
  .tabs .on {
    border-color: var(--accent);
    color: var(--text);
  }
  .button {
    align-self: center;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    min-height: 52px;
    padding: 8px 20px;
    border: 1px solid var(--accent);
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
    text-align: center;
  }
  .button :global(svg) {
    flex: none;
  }
  .button.second {
    border-color: var(--line-strong);
    background: none;
    color: var(--accent);
  }
  .big {
    align-self: center;
    display: grid;
    color: var(--accent);
  }
  .files {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }
  .files span {
    display: grid;
    place-items: center;
    min-height: 56px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--accent);
    font-weight: 600;
  }
  .song {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 4px;
  }
  .art {
    display: grid;
    place-items: center;
    flex: none;
    width: 48px;
    height: 48px;
    background: var(--bg-active);
    color: var(--text-dim);
  }
  .words {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .word {
    display: block;
    width: 45%;
    height: 8px;
    border-radius: var(--radius-s);
    background: var(--line-strong);
  }
  .word.long {
    width: 80%;
    background: var(--text-faint);
  }
  .progress {
    height: 4px;
    background: var(--line-strong);
  }
  .progress span {
    display: block;
    width: 62%;
    height: 100%;
    background: var(--accent);
  }
  .separate {
    flex: none;
    padding: 10px 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--accent);
    font-weight: 600;
  }
  .title,
  .take,
  .channel {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 40px;
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
  }
  .mark {
    display: grid;
    place-items: center;
    flex: none;
    width: 36px;
    height: 36px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--text-dim);
  }
  .active .mark {
    border-color: var(--accent);
    color: var(--accent);
  }
  .stem {
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    color: var(--c);
  }
  .level {
    position: relative;
    flex: 1;
    height: 4px;
    background: linear-gradient(to right, var(--c) var(--level), var(--line-strong) var(--level));
  }
  .level span {
    position: absolute;
    top: -10px;
    left: calc(var(--level) - 7px);
    width: 14px;
    height: 24px;
    border-radius: var(--radius-s);
    background: var(--text);
  }
  .level.chosen span {
    outline: 2px solid var(--accent);
    outline-offset: 4px;
  }
  .keys {
    flex: none;
    display: flex;
    gap: 6px;
  }
  .keys span {
    display: grid;
    place-items: center;
    min-width: 34px;
    height: 34px;
    padding: 0 4px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--text-dim);
    font-size: var(--fs-small);
    font-weight: 600;
  }
  .keys .muted {
    border-color: var(--text);
    background: var(--text);
    color: var(--bg);
  }
  .speed {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: baseline;
    row-gap: 22px;
    padding-bottom: 14px;
  }
  .speed strong {
    color: var(--accent);
    font-size: var(--fs-h1);
    font-weight: 600;
  }
  .speed .level {
    grid-column: 1 / -1;
  }
  .chips {
    display: flex;
    gap: 8px;
  }
  .chips > span {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 0 10px;
    border: 1px solid var(--accent);
    border-radius: var(--radius);
    color: var(--accent);
    font-size: var(--fs-small);
    white-space: nowrap;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 48px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--line-strong);
  }
  .line > span:first-child {
    flex: 1;
    min-width: 0;
  }
  .value {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .arrow {
    display: grid;
    color: var(--text-dim);
    transform: rotate(180deg);
  }
  .switch {
    width: 44px;
    height: 26px;
    border-radius: var(--radius);
    background: linear-gradient(var(--accent-ink), var(--accent-ink)) right 4px center / 16px 16px no-repeat var(--accent);
  }
  .bars {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
  }
  .bars span {
    display: grid;
    place-items: center;
    min-height: 36px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--text-faint);
    font-size: var(--fs-small);
  }
  .bars .part {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    color: var(--text);
  }
  .bars .lit {
    outline-offset: 1px;
  }
  .controls {
    display: flex;
    align-items: center;
    justify-content: space-evenly;
  }
  .controls > span {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
  }
  .controls .play {
    width: 56px;
    height: 56px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
  }
  .record {
    color: var(--danger);
  }
  .formats {
    display: flex;
    align-items: flex-end;
    justify-content: space-evenly;
    gap: 8px;
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .formats > span {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
  }
  .shape {
    border: 1px solid var(--text-faint);
    border-radius: var(--radius-s);
    background: var(--bg-active);
  }
  .ordered {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 44px;
    padding: 0 12px;
    border-bottom: 1px solid var(--line);
    color: var(--text-dim);
  }
  .ordered .word {
    flex: 1;
  }
  .ordered.lifted {
    border: 1px solid var(--accent);
    background: var(--bg-active);
    transform: translateY(-6px);
  }
  .grip {
    display: grid;
  }
  .grip.lit {
    outline-offset: 2px;
    color: var(--accent);
  }
</style>
