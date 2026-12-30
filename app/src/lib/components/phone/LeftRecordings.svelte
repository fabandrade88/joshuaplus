<script lang="ts">
  // What became of a recording that was in progress when the app was closed:
  // saved in its song, or waiting for the user. It never goes away by itself.
  import { formatDate, formatSize, formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import Icon from "../Icon.svelte";
</script>

{#each takes.recovered as take (`${take.songId}/${take.id}`)}
  <section>
    <div class="row">
      <p>{i18n.t("phone.record.recovered", { title: take.title })}</p>
      <button class="icon" aria-label={i18n.t("common.close")} onclick={() => takes.dismissRecovered(take)}><Icon name="close" size={20} /></button>
    </div>
    <button class="action" onclick={() => takes.openRecovered(take)}>{i18n.t("phone.record.openSong")}</button>
  </section>
{/each}
{#each takes.unsaved as left (left.id)}
  <section>
    <p>{left.title === null ? i18n.t("phone.record.leftUnknown") : i18n.t("phone.record.left", { title: left.title })}</p>
    <p class="sub tabular">
      {[formatDate(left.createdUnix, i18n.locale), formatTime(left.lengthSecs), formatSize(left.bytes, i18n.locale)].filter(Boolean).join(" · ")}
    </p>
    {#if left.title !== null}
      <button class="action" disabled={takes.changing || takes.phase !== "idle"} onclick={() => takes.retry(left)}>{i18n.t("phone.record.retry")}</button>
    {/if}
    <button class="delete" disabled={takes.changing || takes.phase !== "idle"} onclick={() => takes.discard(left)}>
      <Icon name="trash" size={18} />{i18n.t("phone.record.discard")}
    </button>
  </section>
{/each}

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0;
    padding: 14px;
    border: 1px solid var(--accent);
    border-radius: var(--radius);
    background: var(--bg-panel);
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .sub {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }
  .row p {
    flex: 1;
    min-width: 0;
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    margin: -10px -10px 0 0;
  }
  .action {
    min-height: 48px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .delete {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    color: var(--danger);
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
