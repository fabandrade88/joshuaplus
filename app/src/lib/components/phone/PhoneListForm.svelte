<script lang="ts">
  // Name and colour of a playlist, new or not.
  import { untrack, type Snippet } from "svelte";
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { MAX_LISTS } from "../../lists.svelte";
  import type { Folder, FolderColor } from "../../types";
  import Icon from "../Icon.svelte";
  import PhoneSheet from "./PhoneSheet.svelte";

  const COLORS: FolderColor[] = ["amber", "rose", "violet", "green", "cyan", "slate"];

  let {
    list,
    onclose,
    oncreate,
    children,
  }: { list?: Folder; onclose: () => void; oncreate?: (list: Folder) => void; children?: Snippet } = $props();

  let name = $state(untrack(() => list?.name ?? ""));
  let color = $state<FolderColor>(untrack(() => list?.color ?? COLORS[app.folders.length % COLORS.length]!));
  let saving = $state(false);
  const most = $derived(app.info?.limits.lists ?? MAX_LISTS);
  const full = $derived(!list && app.folders.length >= most);

  async function save(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!name.trim() || saving) return;
    saving = true;
    if (list) {
      await app.updateFolder(list.id, name.trim(), color);
      onclose();
    } else {
      const created = await app.createFolder(name.trim(), color);
      if (created) oncreate?.(created);
      if (created) onclose();
    }
    saving = false;
  }
</script>

<PhoneSheet title={i18n.t(list ? "phone.lists.edit" : "phone.lists.new")} {onclose}>
  {#if full}
    <p>{i18n.t("phone.lists.full", { n: most })}</p>
  {:else}
    <form onsubmit={save}>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="text-field"
        type="text"
        maxlength="60"
        autocomplete="off"
        autofocus={!list}
        placeholder={i18n.t("phone.lists.name")}
        aria-label={i18n.t("phone.lists.name")}
        bind:value={name}
      />
      <fieldset>
        <legend>{i18n.t("phone.lists.color")}</legend>
        <div class="colors">
          {#each COLORS as c (c)}
            <label style={`--c:var(--folder-${c})`}>
              <input type="radio" name="color" value={c} bind:group={color} aria-label={i18n.t(`phone.lists.color.${c}`)} />
              <span aria-hidden="true">{#if color === c}<Icon name="check" size={22} />{/if}</span>
            </label>
          {/each}
        </div>
      </fieldset>
      <button class="action" type="submit" disabled={!name.trim() || saving}>{i18n.t(list ? "guide.save" : "home.create")}</button>
    </form>
  {/if}
  {@render children?.()}
</PhoneSheet>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 8px 16px 16px;
  }
  p {
    margin: 0;
    padding: 8px 16px 20px;
    line-height: 1.5;
  }
  .text-field {
    min-height: 48px;
    padding: 0 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--text);
    font-family: inherit;
    font-size: max(16px, var(--fs-emph)); /* smaller text makes iOS zoom into the field */
    -webkit-user-select: text;
    user-select: text;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    padding: 0;
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .colors {
    display: flex;
    justify-content: space-between;
    max-width: 360px;
    margin-top: 6px;
  }
  label {
    position: relative;
    display: grid;
    width: 44px;
    height: 44px;
  }
  label input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
  }
  label span {
    display: grid;
    place-items: center;
    margin: 4px;
    border-radius: var(--radius);
    background: var(--c);
    color: var(--accent-ink);
  }
  label input:checked + span {
    outline: 2px solid var(--text);
    outline-offset: 2px;
  }
  label input:focus-visible + span {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .action {
    min-height: 52px;
    padding: 8px 16px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .action:disabled {
    opacity: 0.4;
  }
</style>
