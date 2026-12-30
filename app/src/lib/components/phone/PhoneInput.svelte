<script lang="ts">
  // Sound check: chooses what is recorded, an input and its channels, and
  // shows what each of them hears.
  import { onMount } from "svelte";
  import { peakToMeter } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { channelChoices, channelText, microphone } from "../../microphone.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import Icon from "../Icon.svelte";

  const listening = $derived(microphone.listening);
  const choices = $derived(channelChoices(listening?.channels ?? 0));

  onMount(() => {
    void microphone.open();
    return () => void microphone.close().then(() => takes.refresh());
  });
</script>

<header>
  <button class="icon" aria-label={i18n.t("phone.back")} onclick={() => (microphone.choosing = false)}><Icon name="back" size={24} /></button>
  <h1>{i18n.t("phone.input.title")}</h1>
</header>

<div class="scroll">
  {#if microphone.problem}
    <p role="alert">{microphone.problem}</p>
    <button class="action" onclick={() => microphone.open()}>{i18n.t("phone.record.retry")}</button>
  {:else if !listening}
    <p class="hint" role="status">{i18n.t("phone.record.preparing")}</p>
  {:else}
    <h2 id="inputs">{i18n.t("phone.input.from")}</h2>
    <ul role="radiogroup" aria-labelledby="inputs">
      {#each listening.inputs as input (input.id)}
        <li>
          <button role="radio" aria-checked={input.active} onclick={() => microphone.chooseInput(input.id)}>
            <span class="dot"></span><span class="name">{input.name}</span>
          </button>
        </li>
      {/each}
    </ul>
    {#if listening.refused}
      <p role="alert">{i18n.t(listening.canPick ? "phone.input.refusedPick" : "phone.input.refused", { name: listening.refused })}</p>
    {/if}
    {#if listening.canPick && (listening.refused || listening.inputs.length > 2)}
      <button class="pick" onclick={() => microphone.pickInput()}>{i18n.t("phone.input.pick")}</button>
    {/if}
    <p class="hint">{i18n.t("phone.input.connect")}</p>

    <h2 id="channels">{i18n.t("phone.input.channels")}</h2>
    <ul role="radiogroup" aria-labelledby="channels">
      {#each choices as choice (`${choice.first}${choice.stereo}`)}
        {@const chosen = choice.first === listening.firstChannel && choice.stereo === listening.stereo}
        {@const level = peakToMeter(microphone.level(choice))}
        <li class:inner={!choice.stereo && listening.channels > 1}>
          <button role="radio" aria-checked={chosen} onclick={() => microphone.chooseChannels(choice)}>
            <span class="dot"></span>
            <span class="name">{channelText(choice)}</span>
            <span class="meter" role="meter" aria-label={`${channelText(choice)} · ${i18n.t("phone.record.level")}`} aria-valuemin="0" aria-valuemax="1" aria-valuenow={level}>
              <span style={`width:${level * 100}%`}></span>
            </span>
          </button>
        </li>
      {/each}
    </ul>
    <p class="hint">{i18n.t("phone.input.hint")}</p>
    {#if listening.lowQuality}<p>{i18n.t("phone.record.lowQuality")}</p>{/if}
  {/if}
</div>

{#if !microphone.problem}
  <footer>
    <button class="action" onclick={() => (microphone.choosing = false)}>{i18n.t("phone.input.done")}</button>
  </footer>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px 16px 8px 4px;
    border-bottom: 1px solid var(--line);
  }
  h1 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 600;
  }
  h2 {
    margin: 18px 0 4px;
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 16px 16px;
  }
  p {
    margin: 12px 0;
    line-height: 1.5;
  }
  .hint {
    color: var(--text-dim);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    border-bottom: 1px solid var(--line);
  }
  li button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 52px;
    text-align: left;
  }
  .inner button {
    padding-left: 20px;
  }
  .dot {
    flex: none;
    width: 20px;
    height: 20px;
    border: 2px solid var(--line-strong);
    border-radius: 50%;
  }
  [aria-checked="true"] .dot {
    border: 6px solid var(--accent);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .meter {
    flex: none;
    width: 34%;
    height: 8px;
    background: var(--line-strong);
  }
  .meter span {
    display: block;
    height: 100%;
    background: var(--ok);
  }
  .pick {
    width: 100%;
    min-height: 48px;
    margin-top: 12px;
    border: 1px solid var(--accent);
    border-radius: var(--radius);
    color: var(--accent);
    font-weight: 600;
  }
  footer {
    padding: 12px 16px calc(12px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--line-strong);
    background: var(--bg-raised);
  }
  .action {
    width: 100%;
    min-height: 52px;
    padding: 8px 16px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
</style>
