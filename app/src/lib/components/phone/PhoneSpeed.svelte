<script lang="ts">
  // The song slower or faster in its own key, and in another key at its own
  // speed.
  import { app } from "../../app.svelte";
  import { sliderFill } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { FARTHEST_KEY, FASTEST, SLOWEST, keyText, practice } from "../../practice.svelte";

  const locked = $derived(!app.canPlay || app.songHeld);

  /** Where the finger is; the song follows when it lets go. */
  let speed = $state<number | null>(null);
  let key = $state<number | null>(null);
  const percent = $derived(speed ?? practice.percent);
  const semitones = $derived(key ?? practice.key);
  /** A finger finds whole fives; the buttons have the rest. */
  const five = (value: string) => Math.round(Number(value) / 5) * 5;
</script>

<div class="setting">
  <div class="value">
    <span>{i18n.t("phone.speed.speed")}</span>
    <span class="tempo tabular">{speed === null ? practice.tempoText : ""}</span>
    <strong class="tabular" class:on={percent !== 100} role="status">{percent}%</strong>
  </div>
  <div class="row">
    <button aria-label={i18n.t("phone.speed.slower", { n: 1 })} disabled={locked || percent === SLOWEST} onclick={() => practice.changeSpeed(-1)}>−</button>
    <input
      type="range"
      min={SLOWEST}
      max={FASTEST}
      step="1"
      value={percent}
      disabled={locked}
      aria-label={i18n.t("phone.speed.speed")}
      aria-valuetext={`${percent}%`}
      style={sliderFill(percent, SLOWEST, FASTEST, 100)}
      oninput={(e) => (speed = five(e.currentTarget.value))}
      onchange={(e) => {
        void practice.set(five(e.currentTarget.value), practice.key);
        speed = null;
      }}
    />
    <button aria-label={i18n.t("phone.speed.faster", { n: 1 })} disabled={locked || percent === FASTEST} onclick={() => practice.changeSpeed(1)}>+</button>
  </div>
</div>
<div class="setting">
  <div class="value">
    <span>{i18n.t("phone.speed.key")}</span>
    <strong class="tabular" class:on={semitones !== 0} role="status">{keyText(semitones)}</strong>
  </div>
  <div class="row">
    <button aria-label={i18n.t("phone.speed.lower")} disabled={locked || semitones === -FARTHEST_KEY} onclick={() => practice.changeKey(-1)}>−</button>
    <input
      type="range"
      min={-FARTHEST_KEY}
      max={FARTHEST_KEY}
      step="1"
      value={semitones}
      disabled={locked}
      aria-label={i18n.t("phone.speed.key")}
      aria-valuetext={keyText(semitones)}
      style={sliderFill(semitones, -FARTHEST_KEY, FARTHEST_KEY, 0)}
      oninput={(e) => (key = Number(e.currentTarget.value))}
      onchange={(e) => {
        void practice.set(practice.percent, Number(e.currentTarget.value));
        key = null;
      }}
    />
    <button aria-label={i18n.t("phone.speed.higher")} disabled={locked || semitones === FARTHEST_KEY} onclick={() => practice.changeKey(1)}>+</button>
  </div>
</div>
{#if practice.on}
  <button class="reset" disabled={locked} onclick={() => practice.reset()}>{i18n.t("phone.speed.reset")}</button>
  <p>{#if practice.key !== 0}{i18n.t("phone.speed.drums")}{" "}{/if}{i18n.t("phone.speed.recordings")}</p>
{/if}

<style>
  .setting {
    padding: 14px 0 8px;
    border-bottom: 1px solid var(--line);
  }
  .value {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    font-weight: 500;
  }
  .tempo {
    margin-left: auto;
    color: var(--text-dim);
    font-size: var(--fs-small);
    font-weight: 400;
  }
  strong {
    min-width: 5ch;
    font-size: var(--fs-h1);
    font-weight: 600;
    line-height: 1.2;
    text-align: right;
  }
  strong.on {
    color: var(--accent);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  input {
    flex: 1;
    min-width: 0;
  }
  button {
    min-height: 48px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .row button {
    flex: none;
    width: 48px;
    font-size: var(--fs-h1);
  }
  .reset {
    width: 100%;
    margin-top: 12px;
    padding: 6px 12px;
  }
  p {
    margin: 10px 0 0;
    color: var(--text-dim);
    font-size: var(--fs-small);
    line-height: 1.5;
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
