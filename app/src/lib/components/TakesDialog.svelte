<script lang="ts">
  // Every recording of the open song: which one plays, and deleting the ones
  // the musician does not want any more.
  import { app } from "../app.svelte";
  import { formatDate, formatSize, formatTime } from "../format";
  import { i18n } from "../i18n/index.svelte";
  import { keptTakes } from "../keptTakes.svelte";
  import { MAX_SHIFT_MS, SHIFT_STEP_MS, shiftText } from "../takeTiming";
  import type { TakeEntry } from "../types";
  import Icon from "./Icon.svelte";

  let dialog: HTMLDialogElement | undefined = $state();
  const locked = $derived(keptTakes.changing || app.recording || app.savingTakes);

  $effect(() => {
    if (!dialog) return;
    if (keptTakes.open && !dialog.open) dialog.showModal();
    else if (!keptTakes.open && dialog.open) dialog.close();
  });

  function remove(take: TakeEntry): void {
    const name = `${take.name} · ${formatDate(take.createdUnix, i18n.locale)}`;
    if (window.confirm(i18n.t("record.confirmDelete", { name }))) void keptTakes.remove(take);
  }
</script>

<dialog bind:this={dialog} onclose={() => (keptTakes.open = false)} aria-labelledby="takes-title">
  <header>
    <h2 id="takes-title">{i18n.t("record.kept", { n: keptTakes.recordings, max: keptTakes.most })}</h2>
    <button class="icon-btn" title={i18n.t("common.close")} aria-label={i18n.t("common.close")} onclick={() => (keptTakes.open = false)}>
      <Icon name="close" />
    </button>
  </header>
  <p>{i18n.t("record.keptHint", { max: keptTakes.most })}</p>
  <ul>
    {#each keptTakes.list as take (take.id)}
      <li class:active={take.active}>
        <div class="text">
          <span class="name">{take.name}</span>
          <span class="sub tabular">{formatDate(take.createdUnix, i18n.locale)} · {formatTime(take.lengthSecs)} · <span class="size">{formatSize(take.bytes, i18n.locale)}</span></span>
        </div>
        {#if take.active}
          <div class="timing" role="group" aria-label={`${i18n.t("phone.takes.timing")} · ${take.name}`} title={i18n.t("record.timingHint")}>
            <button class="icon-btn" aria-label={i18n.t("phone.takes.moveEarlier")} disabled={locked || take.shiftMs >= MAX_SHIFT_MS} onclick={() => keptTakes.shift(take, take.shiftMs + SHIFT_STEP_MS)}>◀</button>
            <span class="sub tabular" role="status">{shiftText(take.shiftMs)}</span>
            <button class="icon-btn" aria-label={i18n.t("phone.takes.moveLater")} disabled={locked || take.shiftMs <= -MAX_SHIFT_MS} onclick={() => keptTakes.shift(take, take.shiftMs - SHIFT_STEP_MS)}>▶</button>
          </div>
          <span class="badge">{i18n.t("phone.takes.active")}</span>
        {:else}
          <button class="btn small" disabled={locked} onclick={() => keptTakes.use(take)}>{i18n.t("phone.takes.use")}</button>
        {/if}
        <button class="icon-btn" title={i18n.t("record.deleteTake")} aria-label={`${i18n.t("record.deleteTake")} · ${take.name}`} disabled={locked} onclick={() => remove(take)}>
          <Icon name="trash" size={15} />
        </button>
      </li>
    {/each}
  </ul>
</dialog>

<style>
  dialog {
    width: min(700px, calc(100vw - 32px));
    padding: 0 22px 18px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-l);
    background: var(--bg-panel);
    color: var(--text);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 55%);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 18px 0 6px;
  }
  h2 {
    margin: 0;
    font-size: var(--fs-title);
  }
  p {
    margin: 0 0 12px;
    font-size: var(--fs-small);
    line-height: 1.45;
    color: var(--text-dim);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    max-height: min(420px, 55vh);
    overflow-y: auto;
  }
  li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 0;
    border-top: 1px solid var(--line);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 2px;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: var(--fs-small);
    color: var(--text-dim);
  }
  .size {
    white-space: nowrap;
  }
  .timing {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .timing .sub {
    min-width: 17ch;
    text-align: center;
  }
  .badge {
    padding: 0 10px;
    font-size: var(--fs-small);
    color: var(--accent);
  }
</style>
