<script lang="ts">
  // The playlist a song is in, to put it into another one.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { lists } from "../../lists.svelte";
  import PhoneListForm from "./PhoneListForm.svelte";

  let { id, folder }: { id: string; folder: string | null | undefined } = $props();

  /** No playlist has this id: they are made of letters, digits and dashes. */
  const NEW = "+";
  const current = $derived(app.folderById(folder)?.id ?? "");
  let creating = $state(false);

  async function choose(select: HTMLSelectElement): Promise<void> {
    const list = select.value;
    if (list === NEW) creating = true;
    else if (list) await lists.add(list, [id]);
    else await lists.takeOut(id);
    select.value = current; // also when the song could not be moved
  }
</script>

<label>
  <span>{i18n.t("phone.lists.one")}</span>
  <select value={current} disabled={app.songHeld || lists.changing} onchange={(e) => choose(e.currentTarget)}>
    <option value="">{i18n.t("phone.lists.noList")}</option>
    {#each app.folders as list (list.id)}<option value={list.id}>{list.name}</option>{/each}
    <option value={NEW}>{i18n.t("phone.lists.newOption")}</option>
  </select>
</label>

{#if creating}
  <PhoneListForm onclose={() => (creating = false)} oncreate={(list) => lists.add(list.id, [id])} />
{/if}

<style>
  label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 48px;
  }
  select {
    min-width: 0;
    max-width: 65%;
    min-height: 44px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
    color: var(--text);
    font-family: inherit;
    font-size: max(16px, var(--fs-body)); /* smaller text makes iOS zoom into the field */
    text-overflow: ellipsis;
  }
  select:disabled {
    opacity: 0.4;
  }
</style>
