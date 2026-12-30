<script lang="ts" generics="Row extends { key: string }">
  // A list that renders only the rows near the screen, for folders with
  // thousands of songs. Every row has the same height.
  import type { Snippet } from "svelte";
  import { RowWindow } from "../../rowWindow.svelte";

  let { rows, scroller, label, row }: { rows: Row[]; scroller: HTMLElement | undefined; label: string; row: Snippet<[Row]> } = $props();

  let list = $state<HTMLElement>();
  const near = new RowWindow(
    () => list,
    () => scroller,
    () => rows.length,
  );
</script>

<ul
  bind:this={list}
  aria-label={label}
  style={`padding-top:${near.first * near.rowHeight}px;padding-bottom:${Math.max(0, rows.length - near.last) * near.rowHeight}px`}
>
  {#each rows.slice(near.first, near.last) as item, i (item.key)}
    <li aria-setsize={rows.length} aria-posinset={near.first + i + 1}>{@render row(item)}</li>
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
