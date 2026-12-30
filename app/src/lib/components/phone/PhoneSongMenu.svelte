<script lang="ts">
  // What is done to a song as a file, once in a while.
  import { confirm } from "@tauri-apps/plugin-dialog";
  import { app } from "../../app.svelte";
  import { formatSize } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import type { SongProject } from "../../types";
  import Icon from "../Icon.svelte";
  import PhoneListSelect from "./PhoneListSelect.svelte";
  import PhoneSheet from "./PhoneSheet.svelte";

  let { project, onclose }: { project: SongProject; onclose: () => void } = $props();

  const busy = $derived(app.loadingId !== null || app.songHeld || app.exportProgress !== null);
  const stemsBytes = $derived(app.isSeparated(project) ? (app.songs.find((s) => s.id === project.id)?.stemsBytes ?? 0) : 0);

  /** The new name of the song while it is typed. */
  let newTitle = $state<string | null>(null);
  async function rename(): Promise<void> {
    const title = newTitle?.trim();
    newTitle = null;
    if (title && title !== project.title) await app.renameSong(project.id, title);
  }

  async function free(): Promise<void> {
    await app.freeSongSpace(project.id, project.title);
    onclose();
  }

  async function remove(): Promise<void> {
    const { id, title } = project;
    const n = takes.countOf(id);
    const question = n > 0 ? i18n.t("phone.takes.deleteSong", { title, n }) : i18n.t("song.deleteConfirm", { title });
    if (await confirm(question, { kind: "warning", okLabel: i18n.t("phone.takes.delete"), cancelLabel: i18n.t("common.cancel") })) await app.deleteSong(id);
  }
</script>

<PhoneSheet title={project.title} {onclose}>
  <div class="actions">
    {#if newTitle !== null}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void rename();
        }}
      >
        <!-- svelte-ignore a11y_autofocus -->
        <input type="text" maxlength="200" autofocus aria-label={i18n.t("song.rename")} bind:value={newTitle} />
        <button type="submit">{i18n.t("guide.save")}</button>
      </form>
    {:else}
      <button disabled={app.songHeld} onclick={() => (newTitle = project.title)}><Icon name="edit" size={20} />{i18n.t("song.rename")}</button>
    {/if}
    <div class="list"><PhoneListSelect id={project.id} folder={project.folder} /></div>
    {#if stemsBytes > 0}
      <button disabled={busy} onclick={free}>
        <Icon name="trash" size={20} />
        <span>{i18n.t("phone.free", { size: formatSize(stemsBytes, i18n.locale).replace(" ", "\u00a0") })}<small>{i18n.t("phone.freeHint")}</small></span>
      </button>
    {/if}
    <button class="delete" disabled={app.songHeld || app.exportProgress !== null} onclick={remove}><Icon name="trash" size={20} />{i18n.t("song.delete")}</button>
  </div>
</PhoneSheet>

<style>
  .actions {
    padding: 0 16px 12px;
  }
  .actions > button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 56px;
    padding: 6px 0;
    border-top: 1px solid var(--line);
    text-align: left;
  }
  .list {
    padding: 4px 0;
    border-top: 1px solid var(--line);
  }
  small {
    display: block;
    color: var(--text-dim);
    font-size: var(--fs-small);
    line-height: 1.4;
  }
  .delete {
    color: var(--danger);
  }
  form {
    display: flex;
    gap: 8px;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  input {
    flex: 1;
    min-width: 0;
    min-height: 48px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg);
    font-family: inherit;
    font-size: 16px; /* smaller text makes iOS zoom into the field */
  }
  form button {
    min-height: 48px;
    padding: 6px 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
