<script lang="ts">
  // The recordings of the open song: the one that plays with it, with its
  // volume and timing, and the list of all of them.
  import type { Snippet } from "svelte";
  import { app } from "../../app.svelte";
  import { MAX_TAKE_DB, formatDate, formatSize, formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { inputText, microphone } from "../../microphone.svelte";
  import { takeExtras } from "../../phoneMix";
  import { MAX_SHIFT_MS, SHIFT_STEP_MS, takes } from "../../phoneTakes.svelte";
  import { practice } from "../../practice.svelte";
  import { takeVideo } from "../../takeVideo.svelte";
  import type { TakeEntry } from "../../types";
  import { videoEditor } from "../../videoEditor.svelte";
  import Icon from "../Icon.svelte";
  import LeftRecordings from "./LeftRecordings.svelte";
  import PhoneChannel from "./PhoneChannel.svelte";
  import PhoneVideo from "./PhoneVideo.svelte";

  /** `song`: the channel of all instruments together. */
  let { song }: { song: Snippet } = $props();

  let listed = $state(false);
  let timing = $state(false);
  /** The take whose options are open, and its new name while it is typed. */
  let opened = $state<string | null>(null);
  let newName = $state<string | null>(null);

  const heard = $derived(app.song?.project.takes ?? []);
  const active = $derived(takes.active);
  const separated = $derived(!!app.song && app.isSeparated(app.song.project));
  const bytes = $derived(takes.list.reduce((sum, t) => sum + t.bytes + (t.filmBytes ?? 0), 0));
  const locked = $derived(takes.changing || takes.phase !== "idle");

  // The song with other takes, or another song.
  $effect(() => {
    void app.song;
    void takes.refresh();
  });

  function options(take: TakeEntry): void {
    opened = opened === take.id ? null : take.id;
    newName = null;
  }

  async function rename(take: TakeEntry): Promise<void> {
    const name = newName ?? "";
    newName = null;
    await takes.rename(take, name);
  }

  const shiftText = (ms: number) =>
    ms === 0
      ? i18n.t("phone.takes.timingNone")
      : i18n.t(ms > 0 ? "phone.takes.timingEarlier" : "phone.takes.timingLater", { ms: Math.abs(ms) });
</script>

<section aria-labelledby="takes-title">
  <h2 id="takes-title">{i18n.t("phone.record.title")}</h2>
  <PhoneVideo />
  {#if practice.on}<p class="hint">{i18n.t("phone.speed.recordings")}</p>{/if}
  {#if takes.unsaved.length > 0}<div class="left"><LeftRecordings /></div>{/if}

  {#if takes.list.length === 0 && heard.length === 0}
    <p class="hint">{i18n.t("phone.record.hint")}</p>
  {:else if heard.length === 0}
    <p class="hint">{i18n.t("phone.takes.none")}</p>
  {:else}
    <ul>
      {#each heard as take (take.id)}
        <PhoneChannel
          kind="take"
          name={take.name}
          color="var(--accent)"
          gainDb={take.gainDb}
          muted={take.muted}
          max={MAX_TAKE_DB}
          extras={takeExtras(take)}
          hint={i18n.t("phone.mix.takeHint")}
          onchange={(patch) => void app.updateTake(take.id, patch)}
        />
      {/each}
      {@render song()}
    </ul>
    {#if separated}
      <div class="balance">
        <button class="option" disabled={locked || app.balancing} onclick={() => app.autoBalance()}>
          <Icon name="spark" size={18} />{i18n.t(app.balancing ? "mix.balancing" : "mix.balanceShort")}
        </button>
        <p class="hint">{i18n.t("phone.mix.balanceHint")}</p>
      </div>
    {/if}
  {/if}

  <button class="line" disabled={locked || !takes.canRecord} onclick={() => (microphone.choosing = true)}>
    <span>{i18n.t("phone.input.title")}</span>
    <span class="sub source">{takes.lastInput ? inputText(takes.lastInput) : i18n.t("phone.input.automatic")}</span>
    <span class="arrow forth"><Icon name="back" size={18} /></span>
  </button>

  {#if active}
    <button class="line" aria-expanded={timing} onclick={() => (timing = !timing)}>
      <span>{i18n.t("phone.takes.timing")}</span><span class="sub tabular">{shiftText(active.shiftMs)}</span>
      <span class="arrow" class:open={timing}><Icon name="back" size={18} /></span>
    </button>
    {#if timing}
      <div class="timing">
        <p class="hint">{i18n.t("phone.takes.timingHint")}</p>
        <div class="row">
          <button class="step" aria-label={i18n.t("phone.takes.moveEarlier")} disabled={locked} onclick={() => takes.shift(active, active.shiftMs + SHIFT_STEP_MS)}>−</button>
          <!-- As on a timeline, earlier is to the left. -->
          <input
            type="range"
            min={-MAX_SHIFT_MS}
            max={MAX_SHIFT_MS}
            step={SHIFT_STEP_MS}
            value={-active.shiftMs}
            disabled={locked}
            aria-label={i18n.t("phone.takes.timing")}
            aria-valuetext={shiftText(active.shiftMs)}
            style={`--pct:${((MAX_SHIFT_MS - active.shiftMs) / (2 * MAX_SHIFT_MS)) * 100}%`}
            oninput={(e) => takes.shift(active, -Number(e.currentTarget.value))}
          />
          <button class="step" aria-label={i18n.t("phone.takes.moveLater")} disabled={locked} onclick={() => takes.shift(active, active.shiftMs - SHIFT_STEP_MS)}>+</button>
        </div>
        {#if active.shiftMs !== takes.newShiftMs}
          <button class="option" onclick={() => takes.keepShift(active.shiftMs)}>{i18n.t("phone.takes.timingKeep")}</button>
        {/if}
      </div>
    {/if}
  {/if}

  {#if takes.list.length > 0}
    <button class="line" aria-expanded={listed} onclick={() => (listed = !listed)}>
      <span class="tabular">{i18n.t("phone.takes.all", { n: takes.list.length, size: formatSize(bytes, i18n.locale) })}</span>
      <span class="arrow" class:open={listed}><Icon name="back" size={18} /></span>
    </button>
    {#if listed}
      <ul class="list">
        {#each takes.list as take (take.id)}
          <li>
            <div class="row">
              <button class="icon" aria-label={`${i18n.t("phone.takes.play")} · ${take.name}`} disabled={locked} onclick={() => takes.listen(take)}>
                <Icon name="play" size={22} fill />
              </button>
              <div class="text">
                <span class="name">{take.name}</span>
                <span class="sub tabular">
                  {#if take.active}<span class="badge">{i18n.t("phone.takes.active")}</span>{" · "}{/if}{formatTime(take.lengthSecs)} · {#if take.filmBytes !== null}{i18n.t("phone.video.label")}{" · "}{/if}<span class="size">{formatSize(take.bytes + (take.filmBytes ?? 0), i18n.locale)}</span>
                </span>
                <span class="sub tabular">{formatDate(take.createdUnix, i18n.locale)}</span>
              </div>
              <button class="icon" aria-label={`${i18n.t("phone.takes.more")} · ${take.name}`} aria-expanded={opened === take.id} onclick={() => options(take)}>
                <span class="arrow" class:open={opened === take.id}><Icon name="back" size={20} /></span>
              </button>
            </div>
            {#if opened === take.id && newName !== null}
              <form
                class="row"
                onsubmit={(e) => {
                  e.preventDefault();
                  void rename(take);
                }}
              >
                <input class="text-field" type="text" maxlength="80" aria-label={i18n.t("phone.takes.name")} bind:value={newName} />
                <button class="option" type="submit">{i18n.t("phone.takes.save")}</button>
              </form>
            {:else if opened === take.id}
              <div class="options">
                {#if !take.active}<button class="option" disabled={locked} onclick={() => takes.use(take)}>{i18n.t("phone.takes.use")}</button>{/if}
                {#if take.filmBytes !== null}
                  <button class="option" disabled={locked || app.exportProgress !== null} onclick={() => videoEditor.open(take)}>{i18n.t("phone.video.make")}</button>
                  <button class="option delete" disabled={locked || app.exportProgress !== null} onclick={() => takeVideo.remove(take)}>{i18n.t("phone.video.delete")}</button>
                {/if}
                <button class="option" disabled={locked} onclick={() => (newName = take.name)}>{i18n.t("phone.takes.rename")}</button>
                <button class="option delete" disabled={locked} onclick={() => takes.remove(take)}>{i18n.t("phone.takes.delete")}</button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .size {
    white-space: nowrap;
  }
  section {
    padding: 14px 0 4px;
    border-bottom: 1px solid var(--line-strong);
  }
  h2 {
    margin: 0 0 6px;
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .balance {
    display: grid;
    gap: 8px;
    padding: 12px 0 4px;
  }
  .balance .option {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    border-color: var(--accent);
    color: var(--accent);
    font-weight: 600;
  }
  .left {
    display: grid;
    gap: 10px;
    margin-bottom: 14px;
  }
  .hint {
    margin: 0 0 10px;
    color: var(--text-dim);
    line-height: 1.5;
  }
  .sub {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    min-height: 48px;
    text-align: left;
  }
  .line .sub {
    margin-left: auto;
  }
  .arrow {
    flex: none;
    display: grid;
    color: var(--text-dim);
    transform: rotate(-90deg);
    transition: transform 0.12s;
  }
  .arrow.forth {
    transform: rotate(180deg);
  }
  .source {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .arrow.open {
    transform: rotate(90deg);
  }
  .timing {
    display: grid;
    gap: 8px;
    padding-bottom: 10px;
  }
  .timing .hint {
    margin: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .row input {
    flex: 1;
    min-width: 0;
  }
  .step,
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
  }
  .step {
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    font-size: var(--fs-title);
  }
  .list li {
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .name {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .text .sub {
    display: block;
  }
  .badge {
    color: var(--accent);
  }
  .options {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 8px 0 4px;
  }
  .option {
    min-height: 44px;
    padding: 6px 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .delete {
    color: var(--danger);
  }
  form {
    padding: 8px 0 4px;
  }
  .text-field {
    min-height: 44px;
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
