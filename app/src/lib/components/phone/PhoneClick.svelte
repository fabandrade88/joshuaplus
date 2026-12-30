<script lang="ts">
  // The metronome: its volume, and its tempo and sound behind one line.
  import { app } from "../../app.svelte";
  import { MAX_BOOST_DB, formatBpm } from "../../format";
  import type { MessageKey } from "../../i18n/en";
  import { i18n } from "../../i18n/index.svelte";
  import { STEM_COLORS } from "../../stems";
  import { barBeatAt } from "../../timeline";
  import type { ClickSound } from "../../types";
  import Icon from "../Icon.svelte";
  import PhoneChannel from "./PhoneChannel.svelte";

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
  <section aria-labelledby="click-title">
    <h2 id="click-title">{i18n.t("click.title")}</h2>
    <ul>
      <PhoneChannel
        kind="metronome"
        name={i18n.t("track.volume")}
        color={STEM_COLORS.metronome}
        gainDb={click.gainDb}
        muted={click.muted}
        max={MAX_BOOST_DB}
        onchange={(patch) => void app.updateMetronome(patch)}
      />
    </ul>
    <button class="line" aria-expanded={open} onclick={() => (open = !open)}>
      <span>{i18n.t("phone.click.settings")}</span>
      <span class="sub tabular">{formatBpm(analysis.bpm)} BPM · {analysis.beatsPerBar}/4</span>
      <span class="arrow" class:open><Icon name="back" size={18} /></span>
    </button>

    {#if open}
      <div class="panel">
        <div class="beats" aria-hidden="true">
          {#each Array.from({ length: analysis.beatsPerBar }, (_, i) => i + 1) as b (b)}
            <i class:on={beat === b} class:one={b === 1}></i>
          {/each}
        </div>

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
        <div class="row">
          <button class="option" aria-label={i18n.t("tempo.half")} onclick={() => app.editTempo({ kind: "half" })}>÷2</button>
          <button class="option" aria-label={i18n.t("tempo.double")} onclick={() => app.editTempo({ kind: "double" })}>×2</button>
          <button class="option wide" class:active={app.taps.length > 0} onclick={() => app.tap()}>
            {i18n.t("tempo.tap")}{app.taps.length > 0 ? ` · ${app.taps.length}` : ""}
          </button>
        </div>
        <p>{i18n.t("phone.click.tapHint")}</p>
        {#if app.typedBpmReminder}
          <div class="row between">
            <span class="tabular">{i18n.t("tempo.typed", { bpm: formatBpm(app.typedBpmReminder) })}</span>
            <button class="option" onclick={() => app.useTypedBpm()}>{i18n.t("tempo.useTyped")}</button>
          </div>
        {/if}

        <div class="row">
          <button class="key" aria-label={i18n.t("tempo.earlier")} onclick={() => app.editTempo({ kind: "nudge", value: -NUDGE_SECS })}>◀</button>
          <button class="option wide" onclick={() => app.editTempo({ kind: "downbeatAt", value: app.transport.positionSecs })}>{i18n.t("tempo.downbeat")}</button>
          <button class="key" aria-label={i18n.t("tempo.later")} onclick={() => app.editTempo({ kind: "nudge", value: NUDGE_SECS })}>▶</button>
        </div>
        <p>{i18n.t("phone.click.moveHint")}</p>

        <div class="choices" role="radiogroup" aria-label={i18n.t("tempo.mode")}>
          {#each ["constant", "variable"] as const as mode (mode)}
            {@const on = (analysis.variableTempo ?? false) === (mode === "variable")}
            <button role="radio" aria-checked={on} disabled={app.analyzing} onclick={() => !on && app.reanalyzeTempo(mode)}>
              {i18n.t(mode === "variable" ? "tempo.variableShort" : "tempo.constant")}
            </button>
          {/each}
        </div>
        <button class="option" disabled={app.analyzing} onclick={() => app.reanalyzeTempo("auto")}>
          {app.analyzing ? i18n.t("phone.click.detecting") : i18n.t("phone.click.detect")}
        </button>

        <label class="field">
          <span>{i18n.t("click.sound")}</span>
          <select value={click.sound} onchange={(e) => app.updateMetronome({ sound: e.currentTarget.value as ClickSound })}>
            {#each SOUNDS as s (s)}<option value={s}>{i18n.t(`click.sound.${s}` as MessageKey)}</option>{/each}
          </select>
        </label>
        <label class="field">
          <span>{i18n.t("tempo.signature")}</span>
          <select value={analysis.beatsPerBar} onchange={(e) => app.editTempo({ kind: "beatsPerBar", value: Number(e.currentTarget.value) })}>
            {#each [2, 3, 4, 5, 6, 7] as n (n)}<option value={n}>{n}/4</option>{/each}
          </select>
        </label>
        <div class="field">
          <span>{i18n.t("transport.countIn")}</span>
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
      </div>
    {/if}
  </section>
{/if}

<style>
  section {
    padding-top: 14px;
    border-bottom: 1px solid var(--line-strong);
  }
  h2 {
    margin: 0;
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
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
    padding: 4px 0 18px;
  }
  .panel p {
    margin: -4px 0 4px;
    color: var(--text-dim);
    line-height: 1.5;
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
    font-size: var(--fs-title);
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
    flex: 1;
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
