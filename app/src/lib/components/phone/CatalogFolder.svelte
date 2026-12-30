<script lang="ts">
  // One of the user's folders and its songs that are not in the library yet.
  // Tapping a song copies it into the library and opens it.
  import { catalog } from "../../catalog.svelte";
  import type { FolderRow, FolderRows } from "../../catalogRows";
  import { formatSize } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import Icon from "../Icon.svelte";
  import VirtualRows from "./VirtualRows.svelte";

  let { folder, scroller }: { folder: FolderRows; scroller: HTMLElement | undefined } = $props();

  let section = $state<HTMLElement>();
  $effect(() => {
    if (catalog.reveal !== folder.id || !section) return;
    section.scrollIntoView();
    catalog.reveal = null;
  });

  const searching = $derived(catalog.query.trim() !== "");
  const rows = $derived(catalog.found(folder));
  const open = $derived(searching || !catalog.folded.includes(folder.id));
  const problem = $derived(catalog.problemText(folder.id));
  const scanning = $derived(catalog.scanning === folder.id);

  const summary = $derived.by(() => {
    if (scanning) return i18n.t("phone.catalog.reading");
    if (searching) return i18n.t("phone.catalog.found", { n: rows.length });
    const inLibrary = folder.inLibrary > 0 ? i18n.t("phone.catalog.inLibrary", { n: folder.inLibrary }) : "";
    return [i18n.songs(folder.rows.length + folder.inLibrary), inLibrary].filter(Boolean).join(" · ");
  });

  function songText(song: FolderRow): string {
    if (catalog.copying[song.key]) return i18n.t("phone.catalog.copying");
    const size = song.bytes > 0 ? formatSize(song.bytes, i18n.locale) : null;
    return [song.changed ? i18n.t("phone.catalog.newVersion") : null, size, song.within].filter(Boolean).join(" · ");
  }
</script>

<section bind:this={section} aria-labelledby={`folder-${folder.id}`}>
  <div class="head">
    <h2>
      <button class="toggle" aria-expanded={open} disabled={searching} onclick={() => catalog.toggle(folder.id)}>
        <span class="chevron" class:open><Icon name="back" size={18} /></span>
        <span class="text">
          <span class="title" id={`folder-${folder.id}`}>{folder.name}</span>
          <span class="sub tabular">{summary}</span>
        </span>
      </button>
    </h2>
    {#if !searching}
      <button
        class="icon"
        aria-label={`${folder.name} · ${i18n.t("phone.catalog.rescan")}`}
        disabled={catalog.scanning !== null}
        onclick={() => catalog.rescan(folder.id)}><Icon name="reset" size={20} /></button
      >
      <button class="icon" aria-label={`${folder.name} · ${i18n.t("phone.catalog.remove")}`} onclick={() => catalog.remove(folder)}>
        <Icon name="trash" size={20} />
      </button>
    {/if}
  </div>

  {#if problem}
    <div class="problem" role="alert">
      <p>{problem}</p>
      {#if catalog.problems[folder.id] === "folder_denied"}
        <button class="again" disabled={catalog.adding} onclick={() => catalog.add(folder.id)}>{i18n.t("phone.catalog.reopen")}</button>
      {/if}
    </div>
  {/if}

  {#if open && rows.length > 0}
    <VirtualRows {rows} {scroller} label={folder.name}>
      {#snippet row(song)}
        {@const copying = !!catalog.copying[song.key]}
        <button class="song" disabled={copying} aria-busy={copying} onclick={() => catalog.open(song)}>
          <span class="art"><Icon name="drop" size={20} /></span>
          <span class="text">
            <span class="name">{song.title}</span>
            <span class="sub tabular" class:working={copying}>{songText(song)}</span>
          </span>
        </button>
        {#if !copying}
          <button class="separate" aria-label={`${song.title} · ${i18n.t("phone.separateAll")}`} onclick={() => catalog.separate(song)}>
            {i18n.t("phone.separate")}
          </button>
        {/if}
      {/snippet}
    </VirtualRows>
  {:else if open && !searching && !problem}
    <p class="sub">{i18n.t(folder.inLibrary > 0 ? "phone.catalog.allInLibrary" : "phone.catalog.empty")}</p>
  {/if}
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    scroll-margin-top: 9rem; /* below the search field and the notice */
  }
  .head {
    display: flex;
    align-items: center;
    border-top: 1px solid var(--line-strong);
    padding-top: 8px;
  }
  h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    font: inherit;
  }
  .toggle {
    width: 100%;
    min-height: 48px;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
  }
  .toggle:active:not(:disabled),
  .song:active:not(:disabled),
  .separate:active,
  .again:active {
    background: var(--bg-hover);
  }
  .chevron {
    flex: none;
    display: grid;
    color: var(--text-dim);
    transform: rotate(180deg);
  }
  .chevron.open {
    transform: rotate(-90deg);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .title {
    font-size: var(--fs-emph);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .name,
  .song .sub {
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
    line-height: 1.45;
  }
  .sub.working {
    color: var(--accent);
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    color: var(--text-dim);
  }
  .icon:disabled {
    opacity: 0.4;
  }
  .problem {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--danger);
    border-radius: var(--radius);
    background: var(--bg-panel);
  }
  .problem p {
    margin: 0;
    line-height: 1.5;
  }
  .song {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    text-align: left;
  }
  .art {
    display: grid;
    place-items: center;
    flex: none;
    width: 24px;
    color: var(--text-dim);
  }
  .separate,
  .again {
    flex: none;
    min-width: 44px;
    min-height: 44px;
    padding: 0 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--accent);
    font-weight: 600;
  }
  /* The title needs the room; the open song offers the same. */
  @media (max-width: 374px) {
    .separate {
      display: none;
    }
  }
</style>
