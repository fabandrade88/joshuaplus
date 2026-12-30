<script lang="ts">
  // Everything about one recording: its timing and sound while it plays with
  // the song, its film, its name, and deleting it.
  import { app } from "../../app.svelte";
  import { sliderFill } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { takeExtras } from "../../phoneMix";
  import { takes } from "../../phoneTakes.svelte";
  import { MAX_SHIFT_MS, SHIFT_STEP_MS, shiftText } from "../../takeTiming";
  import { takeVideo } from "../../takeVideo.svelte";
  import type { TakeEntry } from "../../types";
  import { videoEditor } from "../../videoEditor.svelte";
  import Icon from "../Icon.svelte";
  import PhoneAmount from "./PhoneAmount.svelte";
  import PhoneSheet from "./PhoneSheet.svelte";

  let { take, onclose }: { take: TakeEntry; onclose: () => void } = $props();

  /** The new name while it is typed. */
  let newName = $state<string | null>(null);
  const heard = $derived(app.song?.project.takes?.find((t) => t.id === take.id));
  const locked = $derived(takes.changing || takes.phase !== "idle");
  const timing = $derived(shiftText(take.shiftMs));

  async function rename(): Promise<void> {
    const name = newName ?? "";
    newName = null;
    await takes.rename(take, name);
  }
</script>

<PhoneSheet title={take.name} player={take.active} {onclose}>
  <div class="panel">
    {#if heard}
      <div class="timing">
        <span class="name"><span>{i18n.t("phone.takes.timing")}</span><span class="value tabular">{timing}</span></span>
        <!-- As on a timeline, earlier is to the left. -->
        <input
          type="range"
          min={-MAX_SHIFT_MS}
          max={MAX_SHIFT_MS}
          step={SHIFT_STEP_MS}
          value={-take.shiftMs}
          disabled={locked}
          aria-label={i18n.t("phone.takes.timing")}
          aria-valuetext={timing}
          style={sliderFill(-take.shiftMs, -MAX_SHIFT_MS, MAX_SHIFT_MS, 0)}
          oninput={(e) => takes.shift(take, -Number(e.currentTarget.value))}
        />
        <div class="row">
          <button class="option" disabled={locked} onclick={() => takes.shift(take, take.shiftMs + SHIFT_STEP_MS)}>◀ {i18n.t("phone.takes.moveEarlier")}</button>
          <button class="option" disabled={locked} onclick={() => takes.shift(take, take.shiftMs - SHIFT_STEP_MS)}>{i18n.t("phone.takes.moveLater")} ▶</button>
        </div>
        <!-- Always there: the panel grows upwards, and its buttons with it. -->
        <button class="option" disabled={locked || take.shiftMs === takes.newShiftMs} onclick={() => takes.keepShift(take.shiftMs)}>
          {i18n.t(take.shiftMs !== 0 && take.shiftMs === takes.newShiftMs ? "phone.takes.timingKept" : "phone.takes.timingKeep")}
        </button>
      </div>
      {#each takeExtras(heard) as extra (extra.label)}<PhoneAmount {extra} />{/each}
      <p>{i18n.t("phone.mix.takeHint")}</p>
    {:else}
      <p>{i18n.t("phone.takes.toAdjust")}</p>
      <button class="option main" disabled={locked} onclick={() => takes.use(take)}>{i18n.t("phone.takes.use")}</button>
    {/if}
  </div>
  <div class="actions">
    {#if take.filmBytes !== null}
      <button disabled={locked || app.exportProgress !== null} onclick={() => videoEditor.open(take)}><Icon name="video" size={20} />{i18n.t("phone.video.make")}</button>
    {/if}
    {#if newName !== null}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void rename();
        }}
      >
        <!-- svelte-ignore a11y_autofocus -->
        <input class="text-field" type="text" maxlength="80" autofocus aria-label={i18n.t("phone.takes.name")} bind:value={newName} />
        <button class="option" type="submit">{i18n.t("phone.takes.save")}</button>
      </form>
    {:else}
      <button disabled={locked} onclick={() => (newName = take.name)}><Icon name="edit" size={20} />{i18n.t("phone.takes.rename")}</button>
    {/if}
    {#if take.filmBytes !== null}
      <button class="delete" disabled={locked || app.exportProgress !== null} onclick={() => takeVideo.remove(take)}><Icon name="trash" size={20} />{i18n.t("phone.video.delete")}</button>
    {/if}
    <button class="delete" disabled={locked} onclick={() => takes.remove(take)}><Icon name="trash" size={20} />{i18n.t("phone.record.discard")}</button>
  </div>
</PhoneSheet>

<style>
  .panel {
    display: grid;
    gap: 14px;
    padding: 4px 16px 16px;
  }
  .timing {
    display: grid;
    gap: 6px;
  }
  .name {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }
  .value {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  p {
    margin: 0;
    color: var(--text-dim);
    line-height: 1.5;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .option {
    flex: 1;
    min-height: 48px;
    padding: 6px 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .main {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .actions {
    padding: 0 16px 12px;
  }
  .actions > button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 52px;
    border-top: 1px solid var(--line);
    text-align: left;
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
  form .option {
    flex: none;
  }
  .text-field {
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
  button:disabled {
    opacity: 0.4;
  }
</style>
