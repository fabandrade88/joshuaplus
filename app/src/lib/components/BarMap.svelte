<script lang="ts">
  import Icon from "./Icon.svelte";
  // The song as a chart of bars (8 per line, like a lead sheet). Click a bar
  // to jump to it; drag across bars to loop them — loops always snap to bars.
  import { app } from "../app.svelte";
  import { i18n } from "../i18n/index.svelte";
  import { barStep, controlTakes } from "../songKeys";
  import { barCells, energyBetween, inLoop, loopSpan as spanOf, playingCell } from "../barMap";
  import { chordsIn } from "../timeline";

  type Cell = { label: string; start: number; end: number; beats: number[]; intro: boolean };

  const song = $derived(app.song);
  const duration = $derived(song?.project.durationSecs ?? 0);

  /** Loudest unmuted stem per peak bucket (0..1). */
  const energy = $derived.by(() => {
    if (!song) return [] as number[];
    const audible = song.project.tracks.map((t) => !t.muted);
    const n = song.peaks[0]?.length ?? 0;
    return Array.from({ length: n }, (_, i) =>
      song.peaks.reduce((m, p, k) => (audible[k] ? Math.max(m, p[i] ?? 0) : m), 0) / 255,
    );
  });

  const cells = $derived.by((): Cell[] => {
    if (!song) return [];
    return barCells(song.project.analysis, duration).map(({ kind, number, start, end, beats }) => ({
      label: kind === "intro" ? i18n.t("barmap.intro") : String(number),
      start,
      end,
      beats: beats.map(([from, to]) => energyBetween(energy, duration, from, to)),
      intro: kind === "intro",
    }));
  });

  /** Chord names per cell, when chords are shown. */
  const cellChords = $derived.by((): string[][] => {
    const chart = app.chordsOn ? app.chords : null;
    return chart ? cells.map((c) => chordsIn(chart.chords, c.start, c.end).slice(0, 3)) : [];
  });

  // Opening a song (or a new tempo grid) loads what the guides need.
  $effect(() => {
    void song?.project.id;
    void song?.project.analysis.bpm;
    void song?.project.analysis.beats[0];
    app.syncGuides();
  });

  const peakEnergy = $derived(Math.max(0.05, ...cells.flatMap((c) => c.beats)));
  const pos = $derived(app.transport.positionSecs);
  const current = $derived(playingCell(cells, pos));

  // Auto-scroll: keep the playing bar in view, unless the user scrolled
  // the map in the last few seconds.
  let grid: HTMLDivElement | undefined = $state();
  let userScrollUntil = 0;
  $effect(() => {
    const i = current;
    if (!grid || i < 0 || performance.now() < userScrollUntil || dragFrom !== null) return;
    const el = grid.querySelector<HTMLElement>(`[data-i="${i}"]`);
    if (!el) return;
    const g = grid.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    if (r.top < g.top || r.bottom > g.bottom) {
      grid.scrollTo({ top: grid.scrollTop + (r.top - g.top) - (g.height - r.height) / 2, behavior: "smooth" });
    }
  });

  let dragFrom = $state<number | null>(null);
  let dragTo = $state<number | null>(null);

  function cellAt(e: MouseEvent): number | null {
    const el = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-i]");
    return el ? Number(el.dataset.i) : null;
  }
  function down(e: PointerEvent): void {
    if (e.button !== 0) return;
    const i = cellAt(e);
    if (i === null) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragFrom = dragTo = i;
  }
  function move(e: PointerEvent): void {
    if (dragFrom === null) return;
    const i = cellAt(e);
    if (i !== null) dragTo = i;
  }
  /** Loops cells `a..=b`; jumps to the start when outside the new loop. */
  function loopCells(a: number, b: number, jump = false): void {
    const [lo, hi] = [Math.max(0, Math.min(a, b)), Math.min(cells.length - 1, Math.max(a, b))];
    const ca = cells[lo];
    const cb = cells[hi];
    if (!ca || !cb) return;
    void app.setLoopRegion(ca.start, cb.end).then(() => {
      if (jump || pos < ca.start || pos >= cb.end) void app.seek(ca.start);
    });
  }

  /** Index of the first/last cell covered by the current loop. */
  const loopSpan = $derived(spanOf(cells, app.loop));

  function up(e: PointerEvent): void {
    if (dragFrom !== null && dragTo !== null) {
      const [a, b] = [Math.min(dragFrom, dragTo), Math.max(dragFrom, dragTo)];
      if (e.shiftKey && loopSpan) loopCells(Math.min(loopSpan.a, a), Math.max(loopSpan.b, b));
      else if (a !== b) loopCells(a, b);
      else if (cells[a]) void app.seek(cells[a].start);
    }
    dragFrom = dragTo = null;
  }

  function dbl(e: MouseEvent): void {
    // Pointer capture retargets the event to the grid, so locate the bar
    // under the mouse instead of trusting `e.target`.
    const el = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-i]");
    if (!el) return;
    const i = Number(el.dataset.i);
    loopCells(i, i, true);
    if (!app.transport.playing && !app.transport.countingIn) void app.togglePlay();
  }

  /** Repeat `n` bars starting at the playing bar (or the first bar). */
  function repeatBars(n: number): void {
    const start = current >= 0 ? current : cells.findIndex((c) => !c.intro);
    loopCells(Math.max(0, start), Math.max(0, start) + n - 1);
  }

  const loopBarsCount = $derived(loopSpan && app.loopEnabled ? loopSpan.b - loopSpan.a + 1 : 0);
  const loopLabel = $derived.by(() => {
    if (!loopSpan || !app.loopEnabled) return "";
    const a = cells[loopSpan.a]?.label ?? "";
    const b = cells[loopSpan.b]?.label ?? "";
    return loopSpan.a === loopSpan.b ? i18n.t("loop.single", { a }) : i18n.t("loop.active", { a, b });
  });

  /** ← and → move one bar. */
  function onKey(e: KeyboardEvent): void {
    if ((e.key !== "ArrowLeft" && e.key !== "ArrowRight") || e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.defaultPrevented || app.recording || app.videoOpen || controlTakes(e.target as Element | null, e.key, true)) return;
    const to = barStep(cells, current, pos, e.key === "ArrowRight" ? 1 : -1);
    if (to === null) return;
    e.preventDefault();
    void app.seek(to);
  }

  function selected(c: Cell, i: number): boolean {
    if (dragFrom !== null && dragTo !== null) return i >= Math.min(dragFrom, dragTo) && i <= Math.max(dragFrom, dragTo);
    return inLoop(c, app.loop);
  }
</script>

<svelte:window onkeydown={onKey} />

{#if song}
  <section class="map">
    <div class="toolbar">
      <span class="label">{i18n.t("loop.repeat")}</span>
      <div class="seg" role="group" aria-label={i18n.t("loop.repeat")}>
        {#each [1, 2, 4, 8] as n (n)}
          <button
            class:on={loopBarsCount === n}
            title={i18n.t("loop.barsHint", { n })}
            aria-pressed={loopBarsCount === n}
            disabled={app.recording}
            onclick={() => repeatBars(n)}>{n}</button
          >
        {/each}
        <button class="off" disabled={!app.loop || app.recording} onclick={() => app.clearLoop()}>{i18n.t("loop.off")}</button>
      </div>
      {#if loopLabel}<span class="status"><Icon name="loop" size={12} /> {loopLabel}</span>{/if}
      <div class="notes">
        <span class="hint" title={i18n.t("barmap.hint")}>{i18n.t("barmap.hint")}</span>
        <!-- Here and not at the bottom, where the mute and solo buttons are. -->
        {#if app.toast && !app.videoOpen}<div class="toast" role="status">{app.toast}</div>{/if}
      </div>
      {#if app.chordsOn}
        <span class="key tabular">
          {#if app.chordsStatus === "loading"}{i18n.t("guide.chordsLoading")}
          {:else if app.chordsStatus === "failed"}{i18n.t("guide.chordsFailed")}
          {:else if app.chords}{i18n.t("guide.key", { key: app.chords.key })}{/if}
        </span>
      {/if}
      <div class="seg guides" role="group" aria-label={i18n.t("guide.label")}>
        <button class:on={app.chordsOn} aria-pressed={app.chordsOn} title={i18n.t("guide.chordsHint")} onclick={() => app.toggleChords()}
          ><Icon name="chords" size={13} /> {i18n.t("guide.chords")}</button
        >
        <button class:on={app.lyricsOn} aria-pressed={app.lyricsOn} title={i18n.t("guide.lyricsHint")} onclick={() => app.toggleLyrics()}
          ><Icon name="lyrics" size={13} /> {i18n.t("guide.lyrics")}</button
        >
      </div>
    </div>
    <div
      bind:this={grid}
      onwheel={() => (userScrollUntil = performance.now() + 4000)}
      class="grid"
      role="grid"
      tabindex="-1"
      aria-label={i18n.t("song.bar")}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={() => (dragFrom = dragTo = null)}
      ondblclick={dbl}
    >
      {#each cells as cell, i (i)}
        {@const isCurrent = i === current}
        <div
          class="cell"
          class:intro={cell.intro}
          class:current={isCurrent}
          class:selected={selected(cell, i)}
          class:looping={selected(cell, i) && app.loopEnabled && dragFrom === null}
          class:phrase={!cell.intro && (Number(cell.label) - 1) % 4 === 0}
          role="gridcell"
          data-i={i}
        >
          {#if cellChords[i]?.length}
            <span class="label tabular with-chord"
              >{cell.intro ? "" : cell.label}<b class:many={(cellChords[i]?.length ?? 0) > 1}>{cellChords[i]?.join(" ")}</b></span
            >
          {:else}
            <span class="label tabular">{cell.label}</span>
          {/if}
          <div class="beats">
            {#each cell.beats as e, j (j)}
              <i style={`height:${12 + (e / peakEnergy) * 88}%`} class:first={j === 0 && !cell.intro}></i>
            {/each}
          </div>
          {#if isCurrent}
            <div class="progress" style={`width:${((pos - cell.start) / Math.max(0.001, cell.end - cell.start)) * 100}%`}></div>
          {/if}
        </div>
      {/each}
    </div>
  </section>
{/if}

<style>
  .map {
    flex: none;
    padding: 10px 24px;
    border-bottom: 1px solid var(--line);
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 8px;
    min-width: 0;
  }
  .label {
    font-size: var(--fs-label);
    font-weight: 600;
    color: var(--text-faint);
  }
  .seg {
    display: flex;
    padding: 2px;
    border-radius: var(--radius-s);
    background: var(--bg-panel);
    border: 1px solid var(--line);
  }
  .seg button {
    min-width: 28px;
    height: 22px;
    padding: 0 7px;
    border-radius: var(--radius-s);
    font-size: var(--fs-small);
    font-weight: 600;
    color: var(--text-dim);
  }
  .seg button:hover:not(:disabled, .on) {
    color: var(--text);
  }
  .seg button.on {
    background: var(--accent);
    color: var(--accent-ink);
  }
  .seg .off:disabled {
    opacity: 0.4;
  }
  .status {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--fs-small);
    font-weight: 600;
    color: var(--accent);
    white-space: nowrap;
  }
  .notes {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    justify-content: flex-end;
  }
  .toast {
    position: absolute;
    top: 50%;
    right: 0;
    z-index: 45; /* above the chords and lyrics window */
    translate: 0 -14px;
    width: max-content;
    min-width: 240px;
    max-width: max(100%, 320px);
    padding: 5px 12px;
    border-radius: var(--radius-s);
    background: var(--bg-active);
    border: 1px solid var(--accent);
    font-size: var(--fs-small);
    font-weight: 600;
    pointer-events: none;
  }
  .hint {
    font-size: var(--fs-small);
    color: var(--text-faint);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .grid {
    /* Three rows visible; the playing bar is kept in view automatically. */
    max-height: 132px;
    overflow-y: auto;
    scroll-behavior: smooth;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(52px, 1fr));
    grid-auto-rows: 40px;
    gap: 4px;
    user-select: none;
    touch-action: none;
  }
  .cell {
    position: relative;
    overflow: hidden;
    border-radius: var(--radius-s);
    background: var(--bg-panel);
    border: 1px solid var(--line);
    padding: 3px 5px;
    display: flex;
    flex-direction: column;
    cursor: pointer;
    transition: border-color 0.1s, background 0.1s;
  }
  .cell:hover {
    border-color: var(--line-strong);
    background: var(--bg-hover);
  }
  .cell.phrase {
    border-left: 2px solid var(--line-strong);
  }
  .cell.intro {
    background: repeating-linear-gradient(135deg, var(--bg-panel) 0 6px, var(--bg-raised) 6px 12px);
  }
  .label {
    font-family: var(--mono);
    font-size: 11px; /* bar number in a 52 px cell */
    line-height: 1.1;
    font-weight: 600;
    color: var(--text-faint);
  }
  .label.with-chord {
    display: flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
  }
  .label b {
    font-size: 13px;
    font-weight: 700;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .label b.many {
    font-size: 11px;
  }
  .current .label b {
    color: var(--accent);
  }
  .key {
    font-size: var(--fs-small);
    font-weight: 600;
    color: var(--text-dim);
    white-space: nowrap;
  }
  .guides button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .beats {
    flex: 1;
    display: flex;
    align-items: flex-end;
    gap: 2px;
    padding-top: 2px;
  }
  .beats i {
    flex: 1;
    border-radius: 2px 2px 0 0;
    background: var(--bg-active);
  }
  .beats i.first {
    background: var(--bg-active);
  }
  .selected {
    border-color: color-mix(in srgb, var(--accent) 50%, transparent);
    background: var(--bg-panel);
  }
  .looping {
    border-color: var(--accent);
  }
  .looping .beats i {
    background: var(--bg-active);
  }
  .current {
    border-color: var(--text);
    background: var(--bg-active);
    box-shadow: 0 0 0 1px var(--text), 0 6px 20px rgb(0 0 0 / 40%);
  }
  .current .label {
    color: var(--text);
  }
  .current .beats i {
    background: var(--accent);
  }
  .progress {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 3px;
    background: var(--accent);
  }
  /* Short windows: two rows of bars leave the console its height. */
  @media (max-height: 760px) {
    .map {
      padding-top: 6px;
      padding-bottom: 6px;
    }
    .toolbar {
      margin-bottom: 5px;
    }
    .grid {
      max-height: 84px;
      scroll-snap-type: y mandatory;
    }
    .cell {
      scroll-snap-align: start;
    }
  }
</style>
