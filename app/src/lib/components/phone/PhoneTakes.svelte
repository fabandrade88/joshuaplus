<script lang="ts">
  // The recordings of the open song: the one that plays with it beside the
  // song itself, and the list to hear and choose another.
  import { app } from "../../app.svelte";
  import { MAX_TAKE_DB, formatDate, formatSize, formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { inputText, microphone } from "../../microphone.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { practice } from "../../practice.svelte";
  import type { TakeEntry } from "../../types";
  import Icon from "../Icon.svelte";
  import LeftRecordings from "./LeftRecordings.svelte";
  import PhoneChannel from "./PhoneChannel.svelte";
  import PhoneOriginal from "./PhoneOriginal.svelte";
  import PhoneTakeSheet from "./PhoneTakeSheet.svelte";
  import PhoneVideo from "./PhoneVideo.svelte";

  /** The take whose panel is open. */
  let opened = $state<string | null>(null);

  const heard = $derived(app.song?.project.takes ?? []);
  const anySolo = $derived(!!app.song?.project.tracks.some((t) => t.solo));
  const shown = $derived(takes.list.find((t) => t.id === opened));
  const bytes = $derived(takes.list.reduce((sum, t) => sum + t.bytes + (t.filmBytes ?? 0), 0));
  const locked = $derived(takes.changing || takes.phase !== "idle");
  const playing = $derived(app.transport.playing || app.transport.countingIn);

  /** The one that plays stops; any other is chosen and plays. */
  const press = (take: TakeEntry) => (take.active && playing ? app.togglePlay() : takes.listen(take));
</script>

<PhoneVideo />
{#if takes.unsaved.length > 0}<div class="left"><LeftRecordings /></div>{/if}

<button class="line" disabled={locked || !takes.canRecord} onclick={() => (microphone.choosing = true)}>
  <span class="label">{i18n.t("phone.input.title")}</span>
  <span class="sub source">{takes.lastInput ? inputText(takes.lastInput) : i18n.t("phone.input.automatic")}</span>
  <span class="arrow"><Icon name="back" size={18} /></span>
</button>
{#if practice.on}<p class="hint">{i18n.t("phone.speed.recordings")}</p>{/if}

{#if takes.list.length === 0 && heard.length === 0}
  <p class="hint">{i18n.t("phone.record.hint")}</p>
{:else}
  {#if heard.length > 0}
    <ul>
      {#each heard as take (take.id)}
        <PhoneChannel
          kind="take"
          name={take.name}
          color="var(--accent)"
          gainDb={take.gainDb}
          muted={take.muted}
          silenced={anySolo}
          max={MAX_TAKE_DB}
          onchange={(patch) => void app.updateTake(take.id, patch)}
        />
      {/each}
      <PhoneOriginal />
    </ul>
  {/if}

  {#if takes.list.length > 0}
    <h2 class="tabular">{i18n.t("phone.takes.all", { n: takes.list.length, max: takes.most, size: formatSize(bytes, i18n.locale) })}</h2>
    {#if heard.length === 0}<p class="hint">{i18n.t("phone.takes.none")}</p>{/if}
    <ul>
      {#each takes.list as take (take.id)}
        {@const sounds = take.active && playing}
        <li class:active={take.active}>
          <button class="take" aria-current={take.active} aria-label={`${i18n.t(sounds ? "transport.pause" : "phone.takes.play")} · ${take.name}`} disabled={locked} onclick={() => press(take)}>
            <span class="mark"><Icon name={sounds ? "pause" : "play"} size={20} fill /></span>
            <span class="text">
              <span class="name">{take.name}{#if take.active}<span class="badge">{i18n.t("phone.takes.active")}</span>{/if}</span>
              <span class="sub tabular">
                {formatTime(take.lengthSecs)} · {#if take.filmBytes !== null}{i18n.t("phone.video.label")}{" · "}{/if}{formatDate(take.createdUnix, i18n.locale)}
              </span>
            </span>
          </button>
          <button class="icon" aria-label={`${i18n.t("phone.takes.more")} · ${take.name}`} onclick={() => (opened = take.id)}><Icon name="more" size={22} /></button>
        </li>
      {/each}
    </ul>
  {/if}
{/if}

{#if shown}
  <PhoneTakeSheet take={shown} onclose={() => (opened = null)} />
{/if}

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .left {
    display: grid;
    gap: 10px;
    margin: 12px 0;
  }
  h2 {
    margin: 20px 0 6px;
    font-size: var(--fs-small);
    font-weight: 500;
    color: var(--text-dim);
  }
  .hint {
    margin: 12px 0;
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
    gap: 10px;
    width: 100%;
    min-height: 56px;
    border-bottom: 1px solid var(--line);
    text-align: left;
  }
  .label {
    flex: none;
  }
  .source {
    min-width: 0;
    margin-left: auto;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .arrow {
    flex: none;
    display: grid;
    color: var(--text-dim);
    transform: rotate(180deg);
  }
  li {
    display: flex;
    align-items: center;
    border-top: 1px solid var(--line);
  }
  .take {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 64px;
    text-align: left;
  }
  .mark {
    display: grid;
    place-items: center;
    flex: none;
    width: 40px;
    height: 40px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--text-dim);
  }
  .active .mark {
    border-color: var(--accent);
    color: var(--accent);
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
    font-weight: 500;
  }
  .badge {
    margin-left: 10px;
    color: var(--accent);
    font-size: var(--fs-small);
    font-weight: 400;
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 48px;
    height: 48px;
    margin-right: -12px;
    color: var(--text-dim);
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
