<script lang="ts">
  // The song as a chart of its bars. A tap goes to a bar. A part to repeat is
  // chosen by its first and its last bar: touch and hold the first one, or
  // use the button, and then tap the last. No finger has to be dragged over
  // the bars, which is what scrolls them.
  import { onDestroy, untrack } from "svelte";
  import { app } from "../../app.svelte";
  import { barCells, barRows, columnsFor, energyBetween, followScroll, inLoop, loopSpan, playingCell, type BarCell } from "../../barMap";
  import { bars } from "../../bars.svelte";
  import { formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { RowWindow } from "../../rowWindow.svelte";
  import { practice } from "../../practice.svelte";
  import { chordsIn } from "../../timeline";
  import Icon from "../Icon.svelte";

  const HOLD_MS = 450;
  /** A finger that moves more than this scrolls. */
  const SLOP = 8;
  /** After scrolling, the chart waits this long before it follows again. */
  const FREE_MS = 4000;

  const project = $derived(app.song?.project);
  const cells = $derived(project ? barCells(project.analysis, project.durationSecs) : []);
  const timed = $derived(cells[0]?.kind === "time");
  const position = $derived(app.transport.positionSecs);
  const playing = $derived(app.transport.playing || app.transport.countingIn);
  const current = $derived(playingCell(cells, position));
  const chart = $derived(app.chordsOn ? practice.chords : null);

  $effect(() => {
    if (project?.id) void bars.measure();
  });
  // Chords follow the song and its tempo.
  $effect(() => {
    void [project?.id, project?.analysis];
    untrack(() => app.syncGuides());
  });
  onDestroy(() => bars.close());

  // ── Rows ─────────────────────────────────────────────────────────────────
  let scroller = $state<HTMLElement>();
  let grid = $state<HTMLElement>();
  let width = $state(0);
  const columns = $derived(columnsFor(width / parseFloat(getComputedStyle(document.documentElement).fontSize)));
  const rows = $derived(barRows(cells, columns));
  const near = new RowWindow(
    () => grid,
    () => scroller,
    () => rows.length,
  );

  const energies = $derived(
    bars.loudness.length === 0 || !project
      ? []
      : cells.map((c) => c.beats.map(([from, to]) => energyBetween(bars.loudness, project.durationSecs, from, to))),
  );
  const loudest = $derived(energies.reduce((max, beats) => Math.max(max, ...beats), 1));

  // ── Following the song ───────────────────────────────────────────────────
  let freeUntil = 0;
  $effect(() => {
    const box = scroller;
    const release = () => (freeUntil = performance.now() + FREE_MS);
    // A chart that was pushed goes on scrolling without the finger.
    const glide = () => performance.now() < freeUntil && release();
    box?.addEventListener("touchmove", release, { passive: true });
    box?.addEventListener("wheel", release, { passive: true });
    box?.addEventListener("scroll", glide, { passive: true });
  });

  const row = $derived(rows.findIndex((r) => r.includes(current)));
  $effect(() => {
    if (row >= 0) untrack(follow);
  });

  function follow(): void {
    const readsAlong = performance.now() < freeUntil || choosing || grid?.querySelector(":focus-visible");
    if (!scroller || !grid || readsAlong) return;
    const above = grid.offsetTop;
    const to = followScroll(row, near.rowHeight, scroller.scrollTop - above, scroller.clientHeight);
    if (to === null) return;
    const far = Math.abs(to + above - scroller.scrollTop) > 2 * scroller.clientHeight;
    const still = far || matchMedia("(prefers-reduced-motion: reduce)").matches;
    scroller.scrollTo({ top: to === 0 ? 0 : to + above, behavior: still ? "auto" : "smooth" });
  }

  // ── Choosing a part ──────────────────────────────────────────────────────
  let choosing = $state(bars.choosing);
  let from = $state<number | null>(null);
  const span = $derived(loopSpan(cells, app.loop));

  // Bar numbers of another song or tempo say nothing here.
  let shown: BarCell[] | undefined;
  $effect(() => {
    if (shown && shown !== cells) untrack(stopChoosing);
    shown = cells;
  });

  function stopChoosing(): void {
    choosing = false;
    from = null;
  }

  function choose(i: number): void {
    if (from === null) {
      from = i;
      return;
    }
    const [first, last] = [cells[Math.min(from, i)], cells[Math.max(from, i)]];
    stopChoosing();
    if (!first || !last) return;
    void app.setLoopRegion(first.start, last.end).then(() => {
      if (position < first.start || position >= last.end) void app.seek(first.start);
    });
  }

  let holding: ReturnType<typeof setTimeout> | undefined;
  let touched = { x: 0, y: 0 };
  /** The finger that lifts now has held a bar; it does not tap it as well. */
  let held = false;

  function press(e: PointerEvent, i: number): void {
    held = false;
    clearTimeout(holding);
    if (e.button !== 0 || !app.canPlay) return;
    touched = { x: e.clientX, y: e.clientY };
    holding = setTimeout(() => {
      held = choosing = true;
      from = i;
    }, HOLD_MS);
  }

  function slide(e: PointerEvent): void {
    if (Math.hypot(e.clientX - touched.x, e.clientY - touched.y) > SLOP) clearTimeout(holding);
  }

  function tap(i: number): void {
    clearTimeout(holding);
    if (held) held = false;
    else if (choosing) choose(i);
    else if (cells[i]) void app.seek(cells[i].start);
  }

  // ── Texts ────────────────────────────────────────────────────────────────
  const label = (c: BarCell) => (c.kind === "intro" ? i18n.t("barmap.intro") : c.kind === "time" ? formatTime(c.start) : String(c.number));
  const name = (c: BarCell) => (c.kind === "bar" ? i18n.t("phone.bars.bar", { n: c.number }) : label(c));
  const chordsOf = (c: BarCell) => (chart ? chordsIn(chart.chords, c.start, c.end) : []);

  function spoken(c: BarCell, chords: string[]): string {
    return [name(c), chords.join(" "), app.loopEnabled && inLoop(c, app.loop) ? i18n.t("phone.bars.repeated") : ""].filter(Boolean).join(", ");
  }

  /** The part that repeats: as short as it gets, and as it is spoken. */
  const part = $derived.by(() => {
    const [first, last] = [cells[span?.a ?? -1], cells[span?.b ?? -1]];
    if (!app.loop) return { text: "", spoken: "" };
    if (!first || !last || timed) {
      const text = `${formatTime(app.loop.start)} – ${formatTime(app.loop.end)}`;
      return { text, spoken: text };
    }
    const [a, b] = [label(first), label(last)];
    return a === b ? { text: a, spoken: name(first) } : { text: `${a}–${b}`, spoken: i18n.t("phone.bars.range", { a, b }) };
  });

  const question = $derived.by(() => {
    const first = cells[from ?? -1];
    if (first) return i18n.t("phone.bars.last", { from: name(first) });
    return choosing ? i18n.t("phone.bars.first") : "";
  });
</script>

{#if project}
  <header>
    <button data-back class="icon" aria-label={i18n.t("phone.back")} onclick={() => bars.close()}><Icon name="back" size={24} /></button>
    <div class="title">
      <h1>{i18n.t("phone.bars.title")}</h1>
      <span class="sub">{project.title}</span>
    </div>
    <label class="chords">
      <span>{i18n.t("guide.chords")}</span>
      <input type="checkbox" checked={app.chordsOn} onchange={() => app.toggleChords()} />
    </label>
  </header>

  <div class="scroll" bind:this={scroller}>
    <div class="content" bind:clientWidth={width}>
      <p>{i18n.t("phone.bars.hint")}</p>
      {#if timed}<p>{i18n.t("phone.bars.noBeat")}</p>{/if}
      {#if app.chordsOn && app.chordsStatus !== "idle"}
        <p role="status">
          {#if app.chordsStatus === "loading"}{i18n.t("guide.chordsLoading")}
          {:else if app.chordsStatus === "failed"}{i18n.t("guide.chordsFailed")}
          {:else if practice.chords}{i18n.t("guide.key", { key: practice.chords.key })}{/if}
        </p>
      {/if}
      <div
        bind:this={grid}
        role="group"
        aria-label={i18n.t("phone.bars.title")}
        style={`padding-top:${near.first * near.rowHeight}px;padding-bottom:${Math.max(0, rows.length - near.last) * near.rowHeight}px`}
      >
        {#each rows.slice(near.first, near.last) as cellsOfRow (cellsOfRow[0])}
          <div class="row" style={`--columns:${cells[cellsOfRow[0] ?? 0]?.kind === "intro" ? 1 : columns}`}>
            {#each cellsOfRow as i (i)}
              {@const cell = cells[i]}
              {#if cell}
                {@const chords = chordsOf(cell)}
                {@const repeats = inLoop(cell, app.loop)}
                <button
                  class="cell"
                  class:current={i === current}
                  class:part={repeats && !choosing}
                  class:off={!app.loopEnabled}
                  class:from={i === from}
                  aria-label={spoken(cell, chords)}
                  aria-current={i === current ? "true" : undefined}
                  disabled={!app.canPlay}
                  onpointerdown={(e) => press(e, i)}
                  onpointermove={slide}
                  onpointerup={() => clearTimeout(holding)}
                  onpointercancel={() => clearTimeout(holding)}
                  oncontextmenu={(e) => e.preventDefault()}
                  onclick={() => tap(i)}
                >
                  <span class="energy">
                    {#each energies[i] ?? [] as e, j (j)}<i style={`height:${8 + (e / loudest) * 92}%`}></i>{/each}
                  </span>
                  <span class="number tabular">{label(cell)}{#if span?.a === i && !choosing}<Icon name="loop" size={13} />{/if}</span>
                  {#if chords.length > 0}<b class:many={chords.length > 1}>{chords.slice(0, 2).join(" ")}</b>{/if}
                  {#if i === current}
                    <span class="progress" style={`width:${((position - cell.start) / Math.max(0.001, cell.end - cell.start)) * 100}%`}></span>
                  {/if}
                </button>
              {/if}
            {/each}
          </div>
        {/each}
      </div>
    </div>
  </div>

  <footer>
    <p class="question" role="status">{question}</p>
    <div class="part-row">
      {#if choosing}
        <button class="option" onclick={stopChoosing}>{i18n.t("common.cancel")}</button>
      {:else}
        {#if app.loop}
          <button class="option on" class:off={!app.loopEnabled} aria-pressed={app.loopEnabled} aria-label={`${i18n.t("phone.loop.repeat")}: ${part.spoken}`} onclick={() => app.toggleLoop()}>
            <Icon name="loop" size={18} /><span class="tabular">{part.text}</span>
          </button>
          <button class="icon" aria-label={i18n.t("phone.loop.clear")} onclick={() => app.clearLoop()}><Icon name="close" size={20} /></button>
        {/if}
        <button class="option" disabled={!app.canPlay} onclick={() => (choosing = true)}>{i18n.t(app.loop ? "phone.bars.another" : "phone.loop.title")}</button>
      {/if}
    </div>
    <div class="controls">
      <span class="tabular">{cells[current] ? name(cells[current]) : ""}</span>
      <button class="icon" aria-label={i18n.t(app.loop && app.loopEnabled ? "phone.bars.toPart" : "transport.toStart")} disabled={!app.canPlay} onclick={() => app.seek(app.loopEnabled ? (app.loop?.start ?? 0) : 0)}>
        <Icon name="toStart" size={24} />
      </button>
      <button class="play" aria-label={playing ? i18n.t("transport.pause") : i18n.t("transport.play")} disabled={!app.canPlay} onclick={() => app.togglePlay()}>
        <Icon name={playing ? "pause" : "play"} size={30} fill />
      </button>
      <span class="tabular end">{formatTime(position)}</span>
    </div>
  </footer>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px 16px 8px 4px;
    border-bottom: 1px solid var(--line);
  }
  .title {
    flex: 1;
    min-width: 0;
  }
  h1,
  .title .sub {
    display: block;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  h1 {
    font-size: var(--fs-title);
    font-weight: 600;
  }
  .sub {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
  }
  .chords {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    font-size: var(--fs-small);
  }
  .chords input {
    width: 24px;
    height: 24px;
    margin: 0;
    accent-color: var(--accent);
  }
  .scroll {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-anchor: none; /* the chart places its rows itself */
  }
  .content {
    margin: 10px 12px;
  }
  p {
    margin: 0 4px 8px;
    color: var(--text-dim);
    font-size: var(--fs-small);
    line-height: 1.5;
  }
  .row {
    display: grid;
    grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
    gap: 4px;
    height: 4.25rem;
    padding-bottom: 4px;
  }
  .cell {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
    padding: 4px 6px;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: var(--radius-s);
    background: var(--bg-panel);
    text-align: left;
    -webkit-touch-callout: none;
  }
  .energy {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: flex-end;
    gap: 2px;
  }
  .energy i {
    flex: 1;
    background: var(--bg-active);
  }
  .number,
  b {
    position: relative; /* above the energy */
  }
  .number {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    color: var(--text-dim);
    font-size: var(--fs-label);
    line-height: 1.3;
  }
  b {
    max-width: 100%;
    overflow: hidden;
    font-size: var(--fs-title);
    font-weight: 700;
    line-height: 1.35;
  }
  b.many {
    font-size: var(--fs-small);
    line-height: 1.25;
  }
  .part {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, var(--bg-panel));
  }
  .part .energy i {
    background: color-mix(in srgb, var(--accent) 22%, var(--bg-panel));
  }
  .part.off {
    border-style: dashed;
    background: var(--bg-panel);
  }
  .part.off .energy i {
    background: var(--bg-active);
  }
  .part .number :global(svg) {
    color: var(--accent);
  }
  .current {
    border-color: var(--text);
    outline: 1px solid var(--text);
  }
  .current .number,
  .current b {
    color: var(--accent-strong);
  }
  .from {
    border-color: var(--accent);
    outline: 2px solid var(--accent);
  }
  .cell:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .progress {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 4px;
    background: var(--accent);
  }
  footer {
    padding: 8px 16px calc(12px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--line-strong);
    background: var(--bg-raised);
  }
  .question {
    margin: 0 0 8px;
    color: var(--accent-strong);
    font-size: inherit;
  }
  .question:empty {
    display: none;
  }
  .part-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .option {
    flex: 1 1 auto;
    min-width: 0;
    min-height: 44px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 6px 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .option.on {
    white-space: nowrap;
    border-color: var(--accent);
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .option.on.off {
    background: none;
    color: var(--text);
    font-weight: inherit;
  }
  .controls {
    display: grid;
    grid-template-columns: 1fr 44px 64px 1fr;
    align-items: center;
    gap: 12px;
    margin-top: 8px;
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .controls .icon {
    color: var(--text);
  }
  .end {
    text-align: right;
  }
  .play {
    display: grid;
    place-items: center;
    width: 64px;
    height: 56px;
    border-radius: var(--radius-l);
    background: var(--accent);
    color: var(--accent-ink);
  }
  .play:active {
    background: var(--accent-strong);
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
