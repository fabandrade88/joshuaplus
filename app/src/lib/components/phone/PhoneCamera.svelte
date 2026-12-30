<script lang="ts">
  // Films the user while they record with the song. What the camera sees lies
  // behind this page.
  import { i18n } from "../../i18n/index.svelte";
  import { camera } from "../../camera.svelte";
  import { inputText } from "../../microphone.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { practice } from "../../practice.svelte";
  import Icon from "../Icon.svelte";
  import PhoneRecorder from "./PhoneRecorder.svelte";

  const idle = $derived(takes.phase === "idle");
  const input = $derived(takes.lastInput ? inputText(takes.lastInput) : i18n.t("phone.input.automatic"));

  $effect(() => {
    document.documentElement.classList.toggle("camera", camera.view !== null);
    return () => document.documentElement.classList.remove("camera");
  });
</script>

<div class="screen" class:clear={camera.view !== null}>
  <header>
    <button data-back class="round" aria-label={i18n.t("phone.camera.close")} disabled={!idle} onclick={() => camera.hide()}><Icon name="close" size={24} /></button>
    {#if camera.view?.canFlip}
      <button class="round" aria-label={i18n.t("phone.camera.flip")} disabled={!idle} onclick={() => camera.flip()}><Icon name="flip" size={24} /></button>
    {/if}
  </header>

  <div class="view">
    {#if camera.problem}
      <div class="message" role="alert">
        <p>{camera.problem}</p>
        <button class="action" onclick={() => camera.retry()}>{i18n.t("phone.record.retry")}</button>
      </div>
    {:else if !camera.view}
      <p class="message" role="status">{i18n.t("phone.camera.preparing")}</p>
    {:else if takes.notice}
      <div class="message" role="alert">
        <p>{takes.notice}</p>
        <button class="action" onclick={() => (takes.notice = null)}>{i18n.t("common.close")}</button>
      </div>
    {/if}
  </div>

  <div class="controls">
    {#if !idle}
      <PhoneRecorder />
    {:else if camera.view}
      <footer>
        <p>{i18n.t("phone.camera.sound", { input })}</p>
        {#if practice.on}<p>{i18n.t("phone.speed.recordings")}</p>{/if}
        <button class="record" aria-label={i18n.t("phone.camera.start")} disabled={!takes.canRecord} onclick={() => takes.start(true)}><span></span></button>
      </footer>
    {/if}
  </div>
</div>

<style>
  .screen {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template: auto 1fr auto / 1fr;
  }
  /* The picture stays visible behind the controls. */
  .clear {
    --bg-raised: rgb(18 18 18 / 0.6);
  }
  header {
    display: flex;
    justify-content: space-between;
    padding: 8px 12px;
  }
  .round {
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    border-radius: 50%;
    background: rgb(18 18 18 / 0.6);
    color: var(--text);
  }
  .view {
    display: grid;
    place-items: center;
    min-height: 0;
    padding: 16px;
  }
  .message {
    max-width: 420px;
    margin: 0;
    padding: 16px;
    border-radius: var(--radius);
    background: rgb(18 18 18 / 0.85);
    line-height: 1.5;
  }
  .message p {
    margin: 0 0 14px;
  }
  .action {
    width: 100%;
    min-height: 48px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  footer {
    display: grid;
    justify-items: center;
    gap: 12px;
    padding: 12px 16px calc(14px + env(safe-area-inset-bottom));
    background: var(--bg-raised);
  }
  footer p {
    margin: 0;
    line-height: 1.4;
    text-align: center;
  }
  .record {
    display: grid;
    place-items: center;
    width: 76px;
    height: 76px;
    border: 4px solid var(--text);
    border-radius: 50%;
  }
  .record span {
    width: 58px;
    height: 58px;
    border-radius: 50%;
    background: var(--danger);
  }
  button:disabled {
    opacity: 0.35;
  }
  /* On its side, the phone keeps the controls away from the picture. */
  @media (orientation: landscape) {
    .screen {
      grid-template: auto 1fr / 1fr 240px;
    }
    header {
      grid-column: 1 / 3;
    }
    .controls {
      align-self: end;
    }
  }
</style>
