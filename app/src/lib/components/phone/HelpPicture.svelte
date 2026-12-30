<script lang="ts">
  // The part of the app that a card of the guide talks about, drawn as it
  // looks there. What to touch has a frame, the rest stands back.
  import type { Picture } from "../../help/phone";
  import { i18n } from "../../i18n/index.svelte";
  import { STEM_COLORS } from "../../stems";
  import Icon from "../Icon.svelte";
  import StemIcon from "../StemIcon.svelte";

  let { picture: p }: { picture: Picture } = $props();

  const CHANNELS = [
    { stem: "vocals", level: 72, muted: false },
    { stem: "drums", level: 64, muted: true },
    { stem: "bass", level: 80, muted: false },
  ] as const;
  /** Shapes of the video formats, in pixels. */
  const SHAPES = [
    ["9:16", 36, 64],
    ["4:5", 46, 58],
    ["1:1", 54, 54],
    ["16:9", 72, 41],
  ] as const;
</script>

<div class="scene" aria-hidden="true">
  {#if p.kind === "button"}
    <span class="button" class:second={p.second}><Icon name={p.icon} size={20} />{i18n.t(p.label, p.values)}</span>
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
  {:else if p.kind === "mixer"}
    {#each CHANNELS as c, i (c.stem)}
      <div class="channel" style={`--c:${STEM_COLORS[c.stem]};--level:${c.level}%`}>
        <span class="stem" class:lit={p.lit === "more" && i === 1} class:back={p.lit !== "more"}><StemIcon kind={c.stem} size={20} /></span>
        <span class="level" class:back={p.lit !== "level"} class:chosen={p.lit === "level" && i === 1}><span></span></span>
        <span class="keys" class:lit={p.lit === "buttons" && i === 1} class:back={p.lit !== "buttons"}>
          <span class:muted={c.muted && p.lit === "buttons"}>M</span><span>S</span>
        </span>
      </div>
    {/each}
  {:else if p.kind === "line"}
    <div class="line lit">
      <span>{i18n.t(p.label)}</span><span class="value">{typeof p.value === "string" ? i18n.t(p.value) : p.value.text}</span>
      <span class="down"><Icon name="back" size={16} /></span>
    </div>
  {:else if p.kind === "switches"}
    {#each p.labels as label (label)}
      <div class="line"><span>{i18n.t(label)}</span><span class="check"><Icon name="check" size={16} /></span></div>
    {/each}
  {:else if p.kind === "bars"}
    <div class="bars">
      {#each Array.from({ length: 12 }, (_, i) => i + 1) as bar (bar)}
        <span class:part={bar >= 5 && bar <= 8} class:lit={bar === 5 || bar === 8}>{bar}</span>
      {/each}
    </div>
  {:else if p.kind === "controls"}
    <div class="controls">
      <span class="back"><Icon name="toStart" size={24} /></span>
      <span class="play back"><Icon name="play" size={26} fill /></span>
      <span class="record" class:lit={p.lit === "record"} class:back={p.lit !== "record"}><Icon name="record" size={28} fill /></span>
      <span class:lit={p.lit === "video"} class:back={p.lit !== "video"}><Icon name="video" size={26} /></span>
    </div>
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
  .channel {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 40px;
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
    width: 32px;
    height: 32px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--text-dim);
    font-size: var(--fs-small);
    font-weight: 600;
  }
  .keys .muted {
    border-color: var(--danger);
    background: var(--danger);
    color: var(--bg);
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
  .down {
    display: grid;
    color: var(--text-dim);
    transform: rotate(-90deg);
  }
  .check {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: var(--radius-s);
    background: var(--accent);
    color: var(--accent-ink);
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
