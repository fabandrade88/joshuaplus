<script lang="ts" generics="Row extends { key: string; name: string }">
  // A list that is put in order by dragging the handle of a row, which leaves
  // the rest of the row for scrolling. Only the rows near the screen are
  // rendered, and the one that is held. A tap on the handle offers the same
  // without dragging, which is how VoiceOver gets there; a keyboard uses the
  // arrow keys on it.
  import { tick, type Snippet } from "svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { dropPlace, makesRoom } from "../../playlist";
  import { RowWindow } from "../../rowWindow.svelte";
  import Icon from "../Icon.svelte";

  let {
    rows,
    scroller,
    label,
    disabled = false,
    row,
    onmove,
    onhandle,
  }: {
    rows: Row[];
    scroller: HTMLElement | undefined;
    label: string;
    disabled?: boolean;
    row: Snippet<[Row, number]>;
    onmove: (row: Row, place: number) => void;
    onhandle: (row: Row) => void;
  } = $props();

  /** A finger that moves less than this on the handle taps it. */
  const SLOP = 6;
  /** Held this near to the edge of the screen, the list scrolls by itself. */
  const EDGE = 72;
  const MAX_SPEED = 14; // pixels per frame

  let list = $state<HTMLElement>();
  const near = new RowWindow(
    () => list,
    () => scroller,
    () => rows.length,
  );

  interface Held {
    key: string;
    pointer: number;
    /** Where the finger took it, and how far the list was scrolled then. */
    startY: number;
    startScroll: number;
    y: number;
    scroll: number;
    moving: boolean;
  }
  let held = $state<Held | null>(null);
  let dragged = false;
  let said = $state("");

  const from = $derived(held?.moving ? rows.findIndex((r) => r.key === held?.key) : -1);
  const offset = $derived.by(() => {
    if (!held || from < 0) return 0;
    const way = held.y - held.startY + held.scroll - held.startScroll;
    return Math.min((rows.length - 1 - from) * near.rowHeight, Math.max(-from * near.rowHeight, way));
  });
  const to = $derived(from < 0 ? -1 : dropPlace(from, offset, near.rowHeight, rows.length));

  const shown = $derived.by(() => {
    const places = Array.from({ length: Math.max(0, near.last - near.first) }, (_, i) => near.first + i);
    // The finger holds on to this one, however far the list scrolls.
    if (from >= 0 && from < near.first) places.unshift(from);
    if (from >= near.last) places.push(from);
    return places.flatMap((place) => (rows[place] ? [{ item: rows[place], place }] : []));
  });

  const isHeld = (place: number) => place === from;
  /** Where the row at `place` would be if the finger let go now. */
  const landing = (place: number) => (from < 0 ? place : isHeld(place) ? to : place + makesRoom(place, from, to));
  const shift = (place: number) => (isHeld(place) ? offset : (landing(place) - place) * near.rowHeight);

  function grab(e: PointerEvent, key: string): void {
    dragged = false;
    if (held || disabled || !scroller || e.button !== 0) return;
    const scroll = scroller.scrollTop;
    held = { key, pointer: e.pointerId, startY: e.clientY, startScroll: scroll, y: e.clientY, scroll, moving: false };
  }

  function drag(e: PointerEvent): void {
    if (!held || e.pointerId !== held.pointer) return;
    held.y = e.clientY;
    if (held.moving || Math.abs(held.y - held.startY) < SLOP) return;
    held.moving = dragged = true;
    list?.setPointerCapture(e.pointerId);
    requestAnimationFrame(scrollAtEdge);
  }

  function scrollAtEdge(): void {
    if (!held?.moving || !scroller) return;
    const box = scroller.getBoundingClientRect();
    const over = Math.max(0, held.y - (box.bottom - EDGE)) - Math.max(0, box.top + EDGE - held.y);
    scroller.scrollTop += Math.min(1, Math.max(-1, over / EDGE)) * MAX_SPEED;
    held.scroll = scroller.scrollTop;
    requestAnimationFrame(scrollAtEdge);
  }

  function drop(e: PointerEvent): void {
    if (e.pointerId !== held?.pointer) return;
    const [item, place] = [rows[from], to];
    const moved = item && place !== from;
    held = null;
    if (moved) move(item, place);
  }

  function cancel(e: PointerEvent): void {
    if (e.pointerId === held?.pointer) held = null;
  }

  function move(item: Row, place: number): void {
    onmove(item, place);
    said = `${item.name}: ${i18n.t("playlist.position", { i: place + 1, n: rows.length })}`;
  }

  async function arrows(e: KeyboardEvent & { currentTarget: HTMLElement }, item: Row, place: number): Promise<void> {
    const next = place + (e.key === "ArrowUp" ? -1 : e.key === "ArrowDown" ? 1 : 0);
    if (next === place || disabled) return;
    e.preventDefault();
    if (!rows[next]) return;
    const handle = e.currentTarget;
    move(item, next);
    await tick();
    handle.focus();
    handle.scrollIntoView({ block: "nearest" });
  }
</script>

<!-- The handles take the focus; the list only hears where the finger goes. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<ul
  bind:this={list}
  class:sorting={from >= 0}
  aria-label={label}
  style={`height:${rows.length * 4}rem`}
  onpointermove={drag}
  onpointerup={drop}
  onpointercancel={cancel}
>
  {#each shown as { item, place } (item.key)}
    <li
      class:held={isHeld(place)}
      aria-setsize={rows.length}
      aria-posinset={place + 1}
      style={`top:${place * 4}rem;transform:translateY(${shift(place)}px)`}
    >
      {@render row(item, landing(place))}
      <button
        class="handle"
        aria-label={`${item.name} · ${i18n.t("phone.lists.move")}`}
        {disabled}
        onpointerdown={(e) => grab(e, item.key)}
        onclick={() => !dragged && onhandle(item)}
        onkeydown={(e) => arrows(e, item, place)}><Icon name="grip" size={22} /></button
      >
    </li>
  {/each}
</ul>
<p role="status">{said}</p>

<style>
  ul {
    position: relative;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    position: absolute;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    height: 4rem;
    border-top: 1px solid var(--line);
    background: var(--bg);
  }
  .sorting li:not(.held) {
    transition: transform 0.15s;
  }
  li.held {
    z-index: 1;
    background: var(--bg-active);
    outline: 1px solid var(--accent);
  }
  .handle {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 100%;
    color: var(--text-dim);
    touch-action: none; /* it drags the row, not the list */
    -webkit-touch-callout: none;
  }
  .handle:disabled {
    opacity: 0.4;
  }
  p {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (prefers-reduced-motion: reduce) {
    .sorting li:not(.held) {
      transition: none;
    }
  }
</style>
