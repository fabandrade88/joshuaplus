<script lang="ts">
  // The song slower or faster in its own key, and in another key at its own
  // speed.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { FARTHEST_KEY, FASTEST, SLOWEST, keyText, practice } from "../../practice.svelte";
  import Icon from "../Icon.svelte";

  const SPEED_STEPS = [-5, -1, 1, 5] as const;
  const KEY_STEPS = [-1, 1] as const;

  let open = $state(false);
  const locked = $derived(!app.canPlay || app.songHeld);
</script>

<button class="line" aria-expanded={open} onclick={() => (open = !open)}>
  <span>{i18n.t("phone.speed.title")}</span>
  <span class="sub tabular" class:on={practice.on}>{practice.on ? practice.text : i18n.t("phone.speed.original")}</span>
  <span class="arrow" class:open><Icon name="back" size={18} /></span>
</button>
{#if open}
  <div class="panel">
    <div class="value" role="status">
      <span>{i18n.t("phone.speed.speed")}</span>
      <strong class="tabular">{practice.speedText}</strong>
      <span class="tempo tabular">{practice.tempoText}</span>
    </div>
    <div class="row">
      {#each SPEED_STEPS as step (step)}
        <button
          class="step tabular"
          aria-label={i18n.t(step < 0 ? "phone.speed.slower" : "phone.speed.faster", { n: Math.abs(step) })}
          disabled={locked || practice.percent === (step < 0 ? SLOWEST : FASTEST)}
          onclick={() => practice.changeSpeed(step)}
        >
          {keyText(step)}
        </button>
      {/each}
    </div>
    <div class="value" role="status">
      <span>{i18n.t("phone.speed.key")}</span>
      <strong class="tabular">{keyText(practice.key)}</strong>
    </div>
    <div class="row">
      {#each KEY_STEPS as step (step)}
        <button
          class="step"
          aria-label={i18n.t(step < 0 ? "phone.speed.lower" : "phone.speed.higher")}
          disabled={locked || practice.key === step * FARTHEST_KEY}
          onclick={() => practice.changeKey(step)}
        >
          {step < 0 ? "−" : "+"}
        </button>
      {/each}
    </div>
    <button class="step" disabled={locked || !practice.on} onclick={() => practice.reset()}>{i18n.t("phone.speed.reset")}</button>
    <p>{i18n.t("phone.speed.drums")} {i18n.t("phone.speed.recordings")}</p>
  </div>
{/if}

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 48px;
    text-align: left;
  }
  .sub {
    margin-left: auto;
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .sub.on {
    color: var(--accent);
  }
  .arrow {
    flex: none;
    display: grid;
    color: var(--text-dim);
    transform: rotate(-90deg);
    transition: transform 0.12s;
  }
  .arrow.open {
    transform: rotate(90deg);
  }
  .panel {
    display: grid;
    gap: 10px;
    padding: 2px 0 14px;
  }
  .value {
    display: flex;
    align-items: baseline;
    gap: 10px;
    color: var(--text-dim);
  }
  strong {
    margin-left: auto;
    color: var(--accent);
    font-size: 30px;
    line-height: 1.1;
  }
  .tempo:not(:empty) {
    min-width: 9ch;
    text-align: right;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .step {
    flex: 1;
    min-height: 48px;
    padding: 6px 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  p {
    margin: 0;
    color: var(--text-dim);
    line-height: 1.5;
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
