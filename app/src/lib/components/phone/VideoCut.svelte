<script lang="ts">
  // The part of the song that a video shows: two handles over the outline
  // of the take, and buttons that move them exactly.
  import { app } from "../../app.svelte";
  import { formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import type { OpenFilm } from "../../types";
  import { type End, isWhole, lengthOf } from "../../videoCut";
  import { videoEditor } from "../../videoEditor.svelte";

  let { film }: { film: OpenFilm } = $props();

  const ENDS: End[] = ["from", "to"];

  const whole = $derived(film.part);
  const shape = $derived(film.outline.map((l, i) => `M${i + 0.5} ${48 - (l / 255) * 46}V${52 + (l / 255) * 46}`).join(""));
  const place = (secs: number) => Math.min(1, Math.max(0, (secs - whole.from) / lengthOf(whole))) * 100;
  const part = $derived(videoEditor.part);
  const playing = $derived(app.transport.playing || app.transport.countingIn);
  const names = { from: "phone.edit.begin", to: "phone.edit.end" } as const;

  let track = $state<HTMLElement>();
  /** The end that is dragged, and how far the finger is from it. */
  let held = $state<{ end: End; by: number } | null>(null);

  function secsAt(x: number): number {
    const { left, width } = track?.getBoundingClientRect() ?? { left: 0, width: 1 };
    return whole.from + ((x - left) / width) * lengthOf(whole);
  }

  function hold(e: PointerEvent, end: End): void {
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    held = { end, by: secsAt(e.clientX) - part[end] };
  }

  function drag(e: PointerEvent): void {
    if (held) videoEditor.move(held.end, secsAt(e.clientX) - held.by);
  }

  function key(e: KeyboardEvent, end: End): void {
    const by = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    if (!by) return;
    e.preventDefault();
    videoEditor.step(end, by as 1 | -1);
  }

  /** Whether the music that is heard is that of the video. */
  let listening = $state(false);
  async function listen(): Promise<void> {
    listening = false;
    if (playing) return app.togglePlay();
    await app.seek(part.from);
    await app.togglePlay();
    listening = true;
  }
  $effect(() => {
    if (listening && playing && app.transport.positionSecs >= part.to) void listen();
  });
</script>

<div class="wave">
  <div class="track" bind:this={track}>
    <svg viewBox="0 0 {film.outline.length || 1} 100" preserveAspectRatio="none" aria-hidden="true"><path d={shape} /></svg>
    <span class="off" style={`left:0;width:${place(part.from)}%`}></span>
    <span class="off" style={`right:0;width:${100 - place(part.to)}%`}></span>
    {#if playing}<span class="head" style={`left:${place(app.transport.positionSecs)}%`}></span>{/if}
    {#each ENDS as end (end)}
      <span
        class="handle {end}"
        role="slider"
        tabindex="0"
        aria-label={i18n.t(names[end])}
        aria-valuemin={whole.from}
        aria-valuemax={whole.to}
        aria-valuenow={part[end]}
        aria-valuetext={formatTime(part[end], true)}
        style={`left:${place(part[end])}%`}
        onpointerdown={(e) => hold(e, end)}
        onpointermove={drag}
        onpointerup={() => (held = null)}
        onpointercancel={() => (held = null)}
        onkeydown={(e) => key(e, end)}
      ><span class="grip"></span></span>
    {/each}
  </div>
</div>

{#each ENDS as end (end)}
  <div class="row">
    <span class="name">{i18n.t(names[end])}</span>
    <button class="step" aria-label={`${i18n.t(names[end])}: ${i18n.t("phone.edit.earlier")}`} onclick={() => videoEditor.step(end, -1)}>−</button>
    <span class="time tabular">{formatTime(part[end], true)}</span>
    <button class="step" aria-label={`${i18n.t(names[end])}: ${i18n.t("phone.edit.later")}`} onclick={() => videoEditor.step(end, 1)}>+</button>
  </div>
{/each}

<div class="row both">
  <button class="option" disabled={!app.canPlay} onclick={listen}>{i18n.t(playing ? "phone.edit.stop" : "phone.edit.listen")}</button>
  <button class="option" disabled={isWhole(part, whole)} onclick={() => videoEditor.uncut()}>{i18n.t("phone.edit.uncut")}</button>
</div>

<style>
  .wave {
    /* Room for the grips, which lie outside of the part. */
    padding: 4px 30px;
  }
  .track {
    position: relative;
    height: 72px;
    background: var(--bg-panel);
  }
  svg {
    display: block;
    width: 100%;
    height: 100%;
  }
  path {
    stroke: var(--accent);
    stroke-width: 0.7;
    fill: none;
  }
  .off {
    position: absolute;
    top: 0;
    bottom: 0;
    background: color-mix(in srgb, var(--bg) 78%, transparent);
  }
  .head {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    margin-left: -1px;
    background: var(--text);
  }
  .handle {
    position: absolute;
    top: -4px;
    bottom: -4px;
    width: 46px;
    touch-action: none;
    cursor: ew-resize;
  }
  /* Each one is held from its own side, so they never cover each other. */
  .handle.from {
    margin-left: -42px;
  }
  .handle.to {
    margin-left: -4px;
  }
  .grip {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 18px;
    background: var(--accent);
  }
  .from .grip {
    right: 4px;
    border-radius: var(--radius-l) 0 0 var(--radius-l);
  }
  .to .grip {
    left: 4px;
    border-radius: 0 var(--radius-l) var(--radius-l) 0;
  }
  .grip::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 50%;
    width: 2px;
    height: 24px;
    transform: translate(-50%, -50%);
    background: var(--accent-ink);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
  }
  .both {
    align-items: stretch;
  }
  .name {
    flex: 1;
  }
  .time {
    min-width: 64px;
    text-align: center;
  }
  .step {
    width: 52px;
    min-height: 44px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    font-size: var(--fs-title);
  }
  .option {
    flex: 1;
    min-height: 44px;
    padding: 4px 8px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .option:disabled {
    opacity: 0.4;
  }
</style>
