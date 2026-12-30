<script lang="ts">
  // What can be done with a song of a playlist.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { lists } from "../../lists.svelte";
  import type { Folder } from "../../types";
  import Icon from "../Icon.svelte";
  import PhoneListSelect from "./PhoneListSelect.svelte";
  import PhoneSheet from "./PhoneSheet.svelte";

  let { list, id, onclose }: { list: Folder; id: string; onclose: () => void } = $props();

  const songs = $derived(app.songsIn(list.id));
  const place = $derived(songs.findIndex((s) => s.id === id));
  const song = $derived(songs[place]);
  const last = $derived(songs.length - 1);

  // It went to another playlist, or was deleted.
  $effect(() => {
    if (!song) onclose();
  });

  const go = (to: number) => lists.moveTo(list.id, id, to);
</script>

{#if song}
  <PhoneSheet title={song.title} {onclose}>
    <div class="content">
      <p class="tabular" role="status">{i18n.t("playlist.position", { i: place + 1, n: songs.length })}</p>
      <div class="moves">
        <button disabled={place === 0} onclick={() => go(place - 1)}>{i18n.t("phone.lists.up")}</button>
        <button disabled={place === last} onclick={() => go(place + 1)}>{i18n.t("phone.lists.down")}</button>
        <button disabled={place === 0} onclick={() => go(0)}>{i18n.t("phone.lists.first")}</button>
        <button disabled={place === last} onclick={() => go(last)}>{i18n.t("phone.lists.last")}</button>
      </div>
      <PhoneListSelect {id} folder={list.id} />
      <button class="line" disabled={lists.changing} onclick={() => lists.takeOut(id)}>
        <Icon name="close" size={18} />{i18n.t("phone.lists.takeOut")}
      </button>
      {#if !app.isSeparated(song) && !app.separationOf(id) && !app.isAwaitingEngine(id)}
        <button class="line" onclick={() => app.separateSong(id)}><Icon name="spark" size={18} />{i18n.t("phone.separateAll")}</button>
      {/if}
    </div>
  </PhoneSheet>
{/if}

<style>
  .content {
    padding: 0 16px 12px;
  }
  p {
    margin: 0 0 8px;
    color: var(--text-dim);
  }
  .moves {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    margin-bottom: 8px;
  }
  .moves button {
    min-height: 48px;
    padding: 6px 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .moves button:active,
  .line:active {
    background: var(--bg-hover);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 48px;
    text-align: left;
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
