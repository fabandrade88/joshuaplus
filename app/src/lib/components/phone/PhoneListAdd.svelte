<script lang="ts">
  // Puts songs of the library into a playlist.
  import { app } from "../../app.svelte";
  import { catalog } from "../../catalog.svelte";
  import { matches, searchText } from "../../catalogRows";
  import { i18n } from "../../i18n/index.svelte";
  import { lists } from "../../lists.svelte";
  import type { Folder } from "../../types";
  import PhoneSheet from "./PhoneSheet.svelte";
  import VirtualRows from "./VirtualRows.svelte";

  let { list, onclose }: { list: Folder; onclose: () => void } = $props();

  let query = $state("");
  /** In the order they were tapped, which is the order they are added in. */
  let chosen = $state<string[]>([]);
  let scroller = $state<HTMLElement>();

  const others = $derived(
    app.songs
      .filter((s) => s.folder !== list.id)
      .map((song) => ({ key: song.id, song, search: searchText(`${song.title} ${song.artist ?? ""}`) })),
  );
  const rows = $derived(query.trim() ? others.filter((r) => matches(r.search, query)) : others);

  function toggle(id: string): void {
    chosen = chosen.includes(id) ? chosen.filter((c) => c !== id) : [...chosen, id];
  }

  async function add(): Promise<void> {
    await lists.add(list.id, chosen);
    onclose();
  }
</script>

<PhoneSheet title={`${i18n.t("folder.import")} · ${list.name}`} tall {onclose}>
  <input
    class="search"
    type="search"
    placeholder={i18n.t("phone.catalog.search")}
    aria-label={i18n.t("phone.catalog.search")}
    autocomplete="off"
    autocapitalize="off"
    spellcheck="false"
    enterkeyhint="search"
    bind:value={query}
    onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
  />
  <div class="scroll" bind:this={scroller}>
    <div>
      {#if others.length === 0}
        <p>{i18n.t("phone.lists.addNone")}</p>
      {:else if rows.length === 0}
        <p>{i18n.t("phone.catalog.noMatch", { q: query.trim() })}</p>
      {:else}
        <VirtualRows {rows} {scroller} label={i18n.t("phone.songs")}>
          {#snippet row({ song })}
            {@const other = app.folderById(song.folder)}
            <label>
              <input type="checkbox" checked={chosen.includes(song.id)} disabled={lists.changing} onchange={() => toggle(song.id)} />
              <span class="text">
                <span class="name">{song.title}</span>
                <span class="sub">{[song.artist, other && i18n.t("phone.lists.in", { name: other.name })].filter(Boolean).join(" · ")}</span>
              </span>
            </label>
          {/snippet}
        </VirtualRows>
      {/if}
      {#if others.some((r) => app.folderById(r.song.folder))}<p>{i18n.t("phone.lists.oneOnly")}</p>{/if}
      {#if catalog.folders.length > 0}<p>{i18n.t("phone.lists.fromFolders")}</p>{/if}
    </div>
  </div>
  <footer>
    <button disabled={chosen.length === 0 || lists.changing} onclick={add}>{i18n.t("phone.lists.addCount", { n: chosen.length })}</button>
  </footer>
</PhoneSheet>

<style>
  .search {
    flex: none;
    min-height: 48px;
    margin: 4px 16px 8px;
    padding: 0 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--text);
    font: inherit;
    font-size: max(16px, var(--fs-emph)); /* smaller text makes iOS zoom into the field */
    -webkit-appearance: none;
    appearance: none;
    -webkit-user-select: text;
    user-select: text;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    padding: 0 16px;
    overflow-y: auto;
    overflow-anchor: none; /* the list places its rows itself */
    overscroll-behavior: contain;
  }
  label {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 14px;
  }
  label input {
    flex: none;
    width: 24px;
    height: 24px;
    margin: 0;
    accent-color: var(--accent);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-weight: 500;
  }
  .sub,
  p {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  p {
    margin: 12px 0;
    line-height: 1.5;
  }
  footer {
    padding: 12px 16px;
    border-top: 1px solid var(--line-strong);
  }
  footer button {
    width: 100%;
    min-height: 52px;
    padding: 8px 16px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  footer button:disabled {
    opacity: 0.4;
  }
</style>
