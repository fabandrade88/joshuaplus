<script lang="ts">
  // The user's playlists, at the top of the library.
  import { app } from "../../app.svelte";
  import { glyphsFor } from "../../folderGlyph";
  import { i18n } from "../../i18n/index.svelte";
  import { lists } from "../../lists.svelte";
  import FolderGlyph from "../FolderGlyph.svelte";
  import Icon from "../Icon.svelte";
  import PhoneListForm from "./PhoneListForm.svelte";

  /** More than these are shown when asked for: the songs come below. */
  const FIRST = 5;

  const shown = $derived(lists.unfolded ? app.folders : app.folders.slice(0, FIRST));
  const glyphs = $derived(glyphsFor(app.folders));
  const counts = $derived.by(() => {
    const n = new Map<string, number>();
    for (const { folder } of app.songs) if (folder) n.set(folder, (n.get(folder) ?? 0) + 1);
    return n;
  });

  let creating = $state(false);
</script>

<section aria-labelledby="lists-title">
  <div class="head">
    <h2 id="lists-title">{i18n.t("phone.lists.title")}</h2>
    <button class="new" onclick={() => (creating = true)}><Icon name="plus" size={18} />{i18n.t("phone.lists.new")}</button>
  </div>
  {#if app.folders.length === 0}
    <p>{i18n.t("phone.lists.none")}</p>
  {:else}
    <ul>
      {#each shown as list (list.id)}
        <li>
          <button class="list" onclick={() => app.openFolder(list.id)}>
            <FolderGlyph id={list.id} color={`var(--folder-${list.color})`} glyph={glyphs.get(list.id)} size={28} />
            <span class="name">{list.name}</span>
            <span class="sub tabular">{i18n.songs(counts.get(list.id) ?? 0)}</span>
          </button>
        </li>
      {/each}
    </ul>
    {#if app.folders.length > FIRST}
      <button class="all" aria-expanded={lists.unfolded} onclick={() => (lists.unfolded = !lists.unfolded)}>
        {lists.unfolded ? i18n.t("phone.lists.less") : i18n.t("phone.lists.all", { n: app.folders.length })}
      </button>
    {/if}
  {/if}
</section>

{#if creating}
  <PhoneListForm onclose={() => (creating = false)} oncreate={(list) => app.openFolder(list.id)} />
{/if}

<style>
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0 12px;
  }
  h2 {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .new {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 44px;
    color: var(--accent);
    font-weight: 600;
  }
  p {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--fs-small);
    line-height: 1.5;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    border-top: 1px solid var(--line);
  }
  .list {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 52px;
    text-align: left;
  }
  .list:active,
  .new:active,
  .all:active {
    background: var(--bg-hover);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .sub {
    flex: none;
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .all {
    width: 100%;
    min-height: 44px;
    border-top: 1px solid var(--line);
    color: var(--text-dim);
  }
</style>
