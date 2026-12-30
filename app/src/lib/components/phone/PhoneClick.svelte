<script lang="ts">
  // The metronome: its volume in the mixer, and a panel with its tempo and
  // sound. What moves the click onto the beat comes last: few songs need it.
  import { app } from "../../app.svelte";
  import { MAX_BOOST_DB, formatBpm } from "../../format";
  import type { MessageKey } from "../../i18n/en";
  import { i18n } from "../../i18n/index.svelte";
  import { STEM_COLORS } from "../../stems";
  import { barBeatAt } from "../../timeline";
  import type { ClickSound } from "../../types";
  import Icon from "../Icon.svelte";
  import PhoneChannel from "./PhoneChannel.svelte";
  import PhoneSheet from "./PhoneSheet.svelte";

  const SOUNDS: ClickSound[] = ["classic", "woodblock", "beep", "cowbell", "sticks", "drums"];
  const COUNT_INS = [0, 1, 2, 4];
  const [SLOWEST, FASTEST] = [20, 400];
  /** One press moves the click by this much. */
  const NUDGE_SECS = 0.01;

  const project = $derived(app.song?.project);
  const analysis = $derived(project?.analysis);
  const click = $derived(project?.metronome);
  const countIn = $derived(click?.countIn ? click.countInBars : 0);
  const beat = $derived(
    analysis && (app.transport.playing || app.transport.countingIn) ? (barBeatAt(analysis, app.transport.positionSecs)?.beat ?? 0) : 0,
  );

  let open = $state(false);
  let fixing = $state(false);
  /** The tempo while it is typed. */
  let typed = $state<string | null>(null);

  function setBpm(bpm: number): void {
    if (!analysis || !Number.isFinite(bpm) || Math.abs(bpm - analysis.bpm) < 0.005) return;
    if (bpm < SLOWEST || bpm > FASTEST) return app.notify(i18n.t("tempo.bpmRange"));
    void app.editTempo({ kind: "setBpm", value: { bpm, anchor: app.transport.positionSecs } });
  }

  function commit(): void {
    if (typed !== null) setBpm(Number(typed.replace(",", ".")));
    typed = null;
  }

  /** To the next whole number, down or up. */
  const step = (by: 1 | -1) => analysis && setBpm(by > 0 ? Math.floor(analysis.bpm + 0.005) + 1 : Math.ceil(analysis.bpm - 0.005) - 1);
</script>

{#if analysis && click}
  <PhoneChannel
    kind="metronome"
    name={i18n.t("click.title")}
    color={STEM_COLORS.metronome}
    gainDb={click.gainDb}
    muted={click.muted}
    max={MAX_BOOST_DB}
    settings={{ label: i18n.t("phone.click.settings"), open: () => (open = true) }}
    onchange={(patch) => void app.updateMetronome(patch)}
  />

  {#if open}
    <PhoneSheet title={i18n.t("click.title")} player onclose={() => (open = false)}>
      <div class="panel">
        <div class="beats" aria-hidden="true">
          {#each Array.from({ length: analysis.beatsPerBar }, (_, i) => i + 1) as b (b)}
            <i class:on={beat === b} class:one={b === 1}></i>
          {/each}
        </div>
        <label class="field">
          <span>{i18n.t("click.sound")}</span>
          <select value={click.sound} onchange={(e) => app.updateMetronome({ sound: e.currentTarget.value as ClickSound })}>
            {#each SOUNDS as s (s)}<option value={s}>{i18n.t(`click.sound.${s}` as MessageKey)}</option>{/each}
          </select>
        </label>
        <div class="field">
          <span>{i18n.t("phone.click.countIn")}</span>
          <div class="choices" role="radiogroup" aria-label={i18n.t("click.barsHint")}>
            {#each COUNT_INS as bars (bars)}
              <button
                role="radio"
                aria-checked={countIn === bars}
                onclick={() => app.updateMetronome(bars === 0 ? { countIn: false } : { countIn: true, countInBars: bars })}
              >
                {bars === 0 ? i18n.t("click.off") : bars}
              </button>
            {/each}
          </div>
        </div>

        <button class="line" aria-expanded={fixing} onclick={() => (fixing = !fixing)}>
          <span>{i18n.t("phone.click.fix")}</span><span class="arrow" class:open={fixing}><Icon name="back" size={18} /></span>
        </button>
        {#if fixing}
          <button class="option" class:active={app.taps.length > 0} onclick={() => app.tap()}>
            {i18n.t("phone.click.tap")}{app.taps.length > 0 ? ` · ${app.taps.length}` : ""}
          </button>
          <p>{i18n.t("phone.click.tapHint")}</p>
          <span class="heading">{i18n.t("phone.click.tempo")}</span>
          <div class="row">
            <button class="key" aria-label={i18n.t("phone.click.slower")} onclick={() => step(-1)}>−</button>
            <label class="bpm">
              <input
                class="tabular"
                type="text"
                inputmode="decimal"
                enterkeyhint="done"
                aria-label={i18n.t("tempo.mode")}
                value={typed ?? formatBpm(analysis.bpm)}
                onfocus={(e) => {
                  typed = formatBpm(analysis.bpm);
                  e.currentTarget.select();
                }}
                oninput={(e) => (typed = e.currentTarget.value)}
                onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                onblur={commit}
              />
              <span>BPM</span>
            </label>
            <button class="key" aria-label={i18n.t("phone.click.faster")} onclick={() => step(1)}>+</button>
          </div>
          {#if app.typedBpmReminder}
            <div class="row between">
              <span class="tabular">{i18n.t("tempo.typed", { bpm: formatBpm(app.typedBpmReminder) })}</span>
              <button class="option" onclick={() => app.useTypedBpm()}>{i18n.t("tempo.useTyped")}</button>
            </div>
          {/if}
          <div class="row">
            <button class="option wide" aria-label={i18n.t("tempo.half")} onclick={() => app.editTempo({ kind: "half" })}>{i18n.t("phone.click.half")}</button>
            <button class="option wide" aria-label={i18n.t("tempo.double")} onclick={() => app.editTempo({ kind: "double" })}>{i18n.t("phone.click.double")}</button>
          </div>
          <div class="row">
            <button class="key" aria-label={i18n.t("phone.click.earlier")} onclick={() => app.editTempo({ kind: "nudge", value: -NUDGE_SECS })}>◀</button>
            <button class="option wide" onclick={() => app.editTempo({ kind: "downbeatAt", value: app.transport.positionSecs })}>{i18n.t("tempo.downbeat")}</button>
            <button class="key" aria-label={i18n.t("phone.click.later")} onclick={() => app.editTempo({ kind: "nudge", value: NUDGE_SECS })}>▶</button>
          </div>
          <p>{i18n.t("phone.click.moveHint")}</p>
          <label class="field">
            <span>{i18n.t("tempo.signature")}</span>
            <select value={analysis.beatsPerBar} onchange={(e) => app.editTempo({ kind: "beatsPerBar", value: Number(e.currentTarget.value) })}>
              {#each [2, 3, 4, 5, 6, 7] as n (n)}<option value={n}>{n}/4</option>{/each}
            </select>
          </label>
          <div class="choices" role="radiogroup" aria-label={i18n.t("tempo.mode")}>
            {#each ["constant", "variable"] as const as mode (mode)}
              {@const on = (analysis.variableTempo ?? false) === (mode === "variable")}
              <button role="radio" aria-checked={on} disabled={app.analyzing} onclick={() => !on && app.reanalyzeTempo(mode)}>
                {i18n.t(mode === "variable" ? "phone.click.follow" : "phone.click.steady")}
              </button>
            {/each}
          </div>
          <button class="option" disabled={app.analyzing} onclick={() => app.reanalyzeTempo("auto")}>
            {app.analyzing ? i18n.t("phone.click.detecting") : i18n.t("phone.click.detect")}
          </button>
        {/if}
      </div>
    </PhoneSheet>
  {/if}
{/if}

<style>
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    min-height: 48px;
    border-top: 1px solid var(--line);
    text-align: left;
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
    gap: 12px;
    padding: 4px 16px 20px;
  }
  .panel p {
    margin: -4px 0 4px;
    color: var(--text-dim);
    line-height: 1.5;
  }
  .heading {
    margin-bottom: -6px;
  }
  .beats {
    display: flex;
    justify-content: center;
    gap: 10px;
  }
  .beats i {
    width: 26px;
    height: 8px;
    background: var(--line-strong);
  }
  .beats i.on {
    background: var(--ok);
  }
  .beats i.on.one {
    background: var(--accent);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .between {
    justify-content: space-between;
  }
  .key,
  .option {
    min-height: 48px;
    padding: 6px 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .key {
    flex: none;
    width: 56px;
    padding: 0;
    font-size: var(--fs-h1);
  }
  .wide {
    flex: 1;
  }
  .active {
    border-color: var(--accent);
    color: var(--accent);
  }
  .bpm {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    justify-content: center;
    gap: 6px;
    color: var(--text-dim);
  }
  .bpm input {
    width: 5ch;
    padding: 4px 0;
    border: 0;
    border-bottom: 1px solid var(--line-strong);
    background: none;
    color: var(--accent);
    font: inherit;
    font-size: 30px;
    font-weight: 600;
    text-align: center;
  }
  .choices {
    display: flex;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .choices button {
    flex: 1 0 auto;
    min-width: 48px;
    min-height: 46px;
    padding: 0 10px;
    color: var(--text-dim);
  }
  .choices button + button {
    border-left: 1px solid var(--line-strong);
  }
  .choices [aria-checked="true"] {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .field {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 48px;
  }
  select {
    min-height: 46px;
    max-width: 60%;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--text);
    font-family: inherit;
    font-size: 16px; /* smaller text makes iOS zoom into the field */
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
