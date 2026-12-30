<script lang="ts">
  // What helps while learning a song: its speed and key, a part that repeats,
  // the chords and the lyrics.
  import { app } from "../../app.svelte";
  import { bars } from "../../bars.svelte";
  import { formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { toLrc } from "../../timeline";
  import Icon from "../Icon.svelte";
  import PhoneSpeed from "./PhoneSpeed.svelte";

  /** The lyrics while they are typed. */
  let draft = $state<string | null>(null);
  async function save(): Promise<void> {
    await app.saveLyrics(draft ?? "");
    draft = null;
  }
  const edit = () => (draft = app.lyrics ? (app.lyrics.synced.length > 0 ? toLrc(app.lyrics.synced) : app.lyrics.plain) : "");
</script>

<PhoneSpeed />
<button class="line" disabled={app.songHeld} onclick={() => bars.open(!app.loop)}>
  <span>{i18n.t("phone.loop.title")}</span>
  <span class="sub tabular" class:on={app.loop && app.loopEnabled}>{app.loop ? `${formatTime(app.loop.start)} – ${formatTime(app.loop.end)}` : i18n.t("phone.loop.choose")}</span>
  <span class="arrow"><Icon name="back" size={18} /></span>
</button>
<button class="line" disabled={app.songHeld} onclick={() => bars.open()}>
  <span>{i18n.t("phone.bars.title")}</span><span class="arrow"><Icon name="back" size={18} /></span>
</button>
<label class="line">
  <span>{i18n.t("guide.chords")}</span>
  <input class="switch" type="checkbox" checked={app.chordsOn} onchange={() => app.toggleChords()} />
</label>
<label class="line">
  <span>{i18n.t("guide.lyrics")}</span>
  <input class="switch" type="checkbox" checked={app.lyricsOn} onchange={() => app.toggleLyrics()} />
</label>
{#if app.lyricsOn}
  <div class="panel">
    {#if draft !== null}
      <textarea rows="8" bind:value={draft} spellcheck="false" placeholder={i18n.t("guide.pastePlaceholder")} aria-label={i18n.t("guide.paste")}></textarea>
      <div class="row">
        <button class="option" onclick={() => (draft = null)}>{i18n.t("guide.cancel")}</button>
        <button class="option on" onclick={save}>{i18n.t("guide.save")}</button>
      </div>
    {:else}
      {#if !app.lyrics && app.lyricsStatus !== "loading"}<p>{i18n.t("phone.lyrics.none")}</p>{/if}
      <div class="row">
        <button class="option" onclick={edit}>{i18n.t(app.lyrics ? "guide.edit" : "guide.paste")}</button>
      </div>
      {#if app.lyrics?.instrumental}<p>{i18n.t("guide.instrumental")}</p>{/if}
      {#if app.lyrics?.source === "lrclib"}<p>{i18n.t("guide.fromLrclib")}</p>{/if}
      {#if app.lyrics?.synced.length}
        <div class="row between">
          <button class="option key" aria-label={i18n.t("guide.earlier")} onclick={() => app.nudgeLyrics(-0.5)}>−</button>
          <span class="tabular">{(app.lyrics.offsetSecs > 0 ? "+" : "") + app.lyrics.offsetSecs.toFixed(1)} s</span>
          <button class="option key" aria-label={i18n.t("guide.later")} onclick={() => app.nudgeLyrics(0.5)}>+</button>
        </div>
      {:else if app.lyrics?.plain}
        <pre>{app.lyrics.plain}</pre>
      {/if}
    {/if}
  </div>
{/if}

<style>
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    min-height: 56px;
    border-bottom: 1px solid var(--line);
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
    transform: rotate(180deg);
  }
  .panel {
    display: grid;
    gap: 10px;
    padding: 12px 0 14px;
  }
  p {
    margin: 0;
    color: var(--text-dim);
    line-height: 1.5;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .option {
    flex: 1;
    min-height: 48px;
    padding: 6px 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .option.on {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .between .key {
    flex: none;
    width: 56px;
    font-size: var(--fs-title);
  }
  .between {
    justify-content: space-between;
  }
  textarea {
    width: 100%;
    padding: 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--text);
    font-family: inherit;
    font-size: 16px; /* smaller text makes iOS zoom into the field */
    line-height: 1.5;
    user-select: text;
  }
  pre {
    margin: 4px 0 0;
    white-space: pre-wrap;
    font-family: inherit;
    line-height: 1.6;
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
