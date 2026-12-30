<script lang="ts">
  // One playlist: its songs in the order they are played.
  import { onMount, tick } from "svelte";
  import { app } from "../../app.svelte";
  import { formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { lists } from "../../lists.svelte";
  import { songText } from "../../songText";
  import type { Folder } from "../../types";
  import Icon from "../Icon.svelte";
  import PhoneListAdd from "./PhoneListAdd.svelte";
  import PhoneListForm from "./PhoneListForm.svelte";
  import PhoneListSong from "./PhoneListSong.svelte";
  import SortableRows from "./SortableRows.svelte";

  let { list }: { list: Folder } = $props();

  const rows = $derived(app.songsIn(list.id).map((song) => ({ key: song.id, name: song.title, song })));
  const length = $derived(rows.reduce((sum, r) => sum + r.song.durationSecs, 0));

  let editing = $state(false);
  let adding = $state(false);
  /** The song whose options are open. */
  let chosen = $state<string | null>(null);

  let scroller = $state<HTMLElement>();
  // Back from a song, the playlist is where the user left it.
  onMount(() => {
    const box = scroller;
    if (lists.scrolled.list === list.id) void tick().then(() => box?.scrollTo(0, lists.scrolled.top));
    const remember = () => (lists.scrolled = { list: list.id, top: box?.scrollTop ?? 0 });
    box?.addEventListener("scroll", remember, { passive: true });
  });
</script>

<header>
  <button data-back class="icon" aria-label={i18n.t("phone.back")} onclick={() => app.goHome()}><Icon name="back" size={24} /></button>
  <span class="color" style={`--c:var(--folder-${list.color})`}></span>
  <h1>{list.name}</h1>
  <button class="icon" aria-label={i18n.t("phone.lists.edit")} onclick={() => (editing = true)}><Icon name="edit" size={20} /></button>
</header>

<div class="scroll" bind:this={scroller}>
  <div class="content">
    <div class="actions">
      {#if rows.length > 0}
        <button class="action" disabled={app.loadingId !== null} onclick={() => lists.play(list.id)}>
          <Icon name="play" size={20} fill />{i18n.t("phone.lists.play")}
        </button>
      {/if}
      <button class="action second" disabled={lists.changing} onclick={() => (adding = true)}>
        <Icon name="plus" size={20} />{i18n.t("folder.import")}
      </button>
    </div>
    {#if rows.length === 0}
      <p class="sub">{i18n.t("phone.lists.empty")}</p>
    {:else}
      <label class="auto">
        <span>{i18n.t("playlist.auto")}</span>
        <input type="checkbox" checked={app.autoAdvance} onchange={() => app.toggleAutoAdvance()} />
      </label>
      <p class="sub tabular">{i18n.songs(rows.length)} · {formatTime(length)}</p>
      <SortableRows
        {rows}
        {scroller}
        label={list.name}
        disabled={lists.changing}
        onmove={(row, place) => lists.moveTo(list.id, row.key, place)}
        onhandle={(row) => (chosen = row.key)}
      >
        {#snippet row({ song }, place)}
          {@const open = app.song?.project.id === song.id}
          <button
            class="song"
            disabled={app.loadingId !== null}
            aria-busy={app.loadingId === song.id}
            aria-current={open ? "true" : undefined}
            onclick={() => lists.open(song.id, list.id)}
          >
            <span class="place tabular" class:open>{#if open}<Icon name="play" size={16} fill />{:else}{place + 1}{/if}</span>
            <span class="text">
              <span class="name">{song.title}</span>
              <span class="sub tabular">{songText(song, app.separationOf(song.id))}</span>
            </span>
          </button>
          <button class="icon" aria-label={`${song.title} · ${i18n.t("phone.takes.more")}`} onclick={() => (chosen = song.id)}>
            <Icon name="more" size={20} />
          </button>
        {/snippet}
      </SortableRows>
      {#if rows.length > 1}<p class="sub">{i18n.t("phone.lists.sortHint")}</p>{/if}
    {/if}
  </div>
</div>

{#if editing}
  <PhoneListForm {list} onclose={() => (editing = false)}>
    <button class="delete" disabled={lists.changing} onclick={() => lists.remove(list)}>
      <Icon name="trash" size={18} />{i18n.t("phone.lists.delete")}
    </button>
  </PhoneListForm>
{/if}
{#if adding}<PhoneListAdd {list} onclose={() => (adding = false)} />{/if}
{#if chosen !== null}<PhoneListSong {list} id={chosen} onclose={() => (chosen = null)} />{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 4px;
    border-bottom: 1px solid var(--line);
  }
  .color {
    flex: none;
    width: 12px;
    height: 12px;
    background: var(--c);
  }
  h1 {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-title);
    font-weight: 600;
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    color: var(--text-dim);
  }
  .scroll {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-anchor: none; /* the list places its rows itself */
  }
  .content {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 16px 4px calc(24px + env(safe-area-inset-bottom)) 16px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 12px;
    padding-right: 12px;
  }
  .action {
    flex: 1 1 auto;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    min-height: 52px;
    padding: 8px 16px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .action:active {
    background: var(--accent-strong);
  }
  .action.second {
    border: 1px solid var(--line-strong);
    background: none;
    color: var(--accent);
  }
  .auto {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-height: 48px;
    padding-right: 12px;
  }
  .auto input {
    flex: none;
    width: 24px;
    height: 24px;
    accent-color: var(--accent);
  }
  .song {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
  }
  .song:active,
  .icon:active {
    background: var(--bg-hover);
  }
  .place {
    display: grid;
    place-items: center;
    flex: none;
    min-width: 28px;
    color: var(--text-dim);
  }
  .place.open {
    color: var(--accent);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name,
  .text .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-weight: 500;
  }
  .sub {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--fs-small);
    line-height: 1.5;
  }
  .delete {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 52px;
    padding: 0 16px;
    border-top: 1px solid var(--line);
    color: var(--danger);
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
