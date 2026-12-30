<script lang="ts">
  // Below the title of a song that was opened from a playlist: where the
  // playlist is, and the songs before and after.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { lists } from "../../lists.svelte";
  import Icon from "../Icon.svelte";

  const list = $derived(lists.playing);
  const still = $derived(app.songHeld || app.loadingId !== null);
  const next = $derived.by(() => {
    const id = lists.neighbour(1);
    return id ? app.songs.find((s) => s.id === id)?.title : undefined;
  });
</script>

{#if list && lists.place >= 0}
  <nav aria-label={i18n.t("phone.lists.one")}>
    <button aria-label={i18n.t("playlist.prev")} disabled={still || lists.place === 0} onclick={() => lists.step(-1)}><Icon name="prev" size={20} /></button>
    <button class="list" disabled={still} onclick={() => app.openFolder(list.id)}>
      <span class="tabular">{list.name} · {i18n.t("playlist.position", { i: lists.place + 1, n: lists.length })}</span>
      <span class="sub">{next ? i18n.t("playlist.next", { title: next }) : i18n.t("phone.lists.end")}</span>
    </button>
    <button aria-label={i18n.t("playlist.nextBtn")} disabled={still || !next} onclick={() => lists.step(1)}><Icon name="next" size={20} /></button>
  </nav>
{/if}

<style>
  nav {
    display: flex;
    align-items: center;
    padding: 0 4px;
    border-bottom: 1px solid var(--line);
  }
  button {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    min-height: 48px;
  }
  button:active {
    background: var(--bg-hover);
  }
  button:disabled {
    opacity: 0.4;
  }
  .list {
    flex: 1;
    min-width: 0;
    grid-template-columns: 100%;
    font-size: var(--fs-small);
  }
  .list span {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    color: var(--text-dim);
  }
</style>
