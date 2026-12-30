<script lang="ts" generics="Row extends { key: string }">
  // A list that renders only the rows near the screen, for folders with
  // thousands of songs. Every row has the same height.
  import type { Snippet } from "svelte";
  import { visibleRows } from "../../catalogRows";

  let { rows, scroller, label, row }: { rows: Row[]; scroller: HTMLElement | undefined; label: string; row: Snippet<[Row]> } = $props();

  let list = $state<HTMLElement>();
  let rowHeight = $state(64); // until a row is measured: 4rem follow the system's text size
  let first = $state(0);
  let last = $state(0);

  function update(): void {
    if (!list || !scroller) return;
    rowHeight = list.firstElementChild?.getBoundingClientRect().height || rowHeight;
    const above = scroller.getBoundingClientRect().top - list.getBoundingClientRect().top;
    [first, last] = visibleRows(above, scroller.clientHeight, rowHeight, rows.length);
  }

  $effect(update);

  $effect(() => {
    if (!scroller) return;
    const box = scroller;
    box.addEventListener("scroll", update, { passive: true });
    // Other parts of the screen that grow or shrink move the list.
    const resized = new ResizeObserver(update);
    resized.observe(box);
    if (box.firstElementChild) resized.observe(box.firstElementChild);
    return () => {
      box.removeEventListener("scroll", update);
      resized.disconnect();
    };
  });
</script>

<ul
  bind:this={list}
  aria-label={label}
  style={`padding-top:${first * rowHeight}px;padding-bottom:${Math.max(0, rows.length - last) * rowHeight}px`}
>
  {#each rows.slice(first, last) as item, i (item.key)}
    <li aria-setsize={rows.length} aria-posinset={first + i + 1}>{@render row(item)}</li>
  {/each}
</ul>

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 4rem;
    border-top: 1px solid var(--line);
  }
</style>
