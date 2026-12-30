<script lang="ts">
  // What helps while learning a song: its speed and key, a part that repeats,
  // the chords and the lyrics.
  import { onMount } from "svelte";
  import { app } from "../../app.svelte";
  import { bars } from "../../bars.svelte";
  import { formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { nearestBar, toLrc } from "../../timeline";
  import Icon from "../Icon.svelte";
  import PhoneSpeed from "./PhoneSpeed.svelte";

  let section = $state<HTMLElement>();
  onMount(() => {
    if (bars.left) section?.scrollIntoView({ block: "center" });
    bars.left = false;
  });

  const project = $derived(app.song?.project);
  const here = $derived(project ? nearestBar(project.analysis, app.transport.positionSecs) : 0);

  let looping = $state(false);
  /** Where the part begins, until its end is set. */
  let from = $state<number | null>(null);
  const begins = $derived(from ?? app.loop?.start ?? null);
  const loopText = $derived(
    from !== null
      ? i18n.t("phone.loop.fromTime", { time: formatTime(from) })
      : app.loop && app.loopEnabled
        ? `${formatTime(app.loop.start)} – ${formatTime(app.loop.end)}`
        : i18n.t("phone.loop.off"),
  );

  function begin(): void {
    const end = app.loop?.end ?? 0;
    if (end > here + 0.1) void app.setLoopRegion(here, end);
    else from = here;
  }

  function end(): void {
    if (here <= (begins ?? 0) + 0.1) return app.notify(i18n.t("phone.loop.tooShort"));
    void app.setLoopRegion(begins ?? 0, here);
    from = null;
  }

  function clear(): void {
    from = null;
    void app.clearLoop();
  }

  /** The song whose lyrics were looked up, so that "nothing found" is said only then. */
  let lookedUp = $state("");
  function lookUp(): void {
    lookedUp = project?.id ?? "";
    void app.loadLyrics(true);
  }

  /** The lyrics while they are typed. */
  let draft = $state<string | null>(null);
  async function save(): Promise<void> {
    await app.saveLyrics(draft ?? "");
    draft = null;
  }
  const edit = () => (draft = app.lyrics ? (app.lyrics.synced.length > 0 ? toLrc(app.lyrics.synced) : app.lyrics.plain) : "");
</script>

<section bind:this={section} aria-labelledby="practice-title">
  <h2 id="practice-title">{i18n.t("phone.practice.title")}</h2>

  <PhoneSpeed />
  <button class="line" aria-expanded={looping} onclick={() => (looping = !looping)}>
    <span>{i18n.t("phone.loop.title")}</span><span class="sub tabular">{loopText}</span>
    <span class="arrow" class:open={looping}><Icon name="back" size={18} /></span>
  </button>
  {#if looping}
    <div class="panel">
      <p>{i18n.t("phone.loop.hint")}</p>
      <div class="row">
        <button class="option" disabled={!app.canPlay} onclick={begin}>{i18n.t("phone.loop.begin")}</button>
        <button class="option" disabled={!app.canPlay} onclick={end}>{i18n.t("phone.loop.end")}</button>
      </div>
      {#if app.loop}
        <div class="row">
          <button class="option" class:on={app.loopEnabled} aria-pressed={app.loopEnabled} onclick={() => app.toggleLoop()}>
            {i18n.t(app.loopEnabled ? "phone.loop.running" : "phone.loop.repeat")}
          </button>
          <button class="option" onclick={clear}>{i18n.t("phone.loop.clear")}</button>
        </div>
      {/if}
    </div>
  {/if}

  <button class="line" disabled={app.songHeld} onclick={() => (bars.showing = true)}>
    <span>{i18n.t("phone.bars.title")}</span><span class="arrow further"><Icon name="back" size={18} /></span>
  </button>
  <label class="line">
    <span>{i18n.t("guide.chords")}</span>
    <input type="checkbox" checked={app.chordsOn} onchange={() => app.toggleChords()} />
  </label>
  <label class="line">
    <span>{i18n.t("guide.lyrics")}</span>
    <input type="checkbox" checked={app.lyricsOn} onchange={() => app.toggleLyrics()} />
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
        {#if !app.lyrics}
          <p role="status">
            {#if app.lyricsStatus === "loading" && lookedUp === project?.id}
              {i18n.t("guide.lyricsLoading")}
            {:else if app.lyricsStatus === "offline"}
              {i18n.t("guide.lyricsOffline")}
            {:else if app.lyricsStatus === "none" && lookedUp === project?.id}
              {i18n.t("guide.lyricsNone", { title: project?.title ?? "" })}
            {:else}
              {i18n.t("phone.lyrics.none")}
            {/if}
          </p>
          <button class="option on" disabled={app.lyricsStatus === "loading"} onclick={lookUp}>{i18n.t("phone.lyrics.lookUp")}</button>
          <p>{i18n.t("phone.lyrics.lookUpHint")}</p>
        {/if}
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
</section>

<style>
  section {
    padding: 14px 0 6px;
    border-bottom: 1px solid var(--line-strong);
  }
  h2 {
    margin: 0 0 4px;
    font-size: var(--fs-emph);
    font-weight: 600;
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
  .sub {
    margin-left: auto;
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .line input {
    width: 24px;
    height: 24px;
    accent-color: var(--accent);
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
  .arrow.further {
    transform: rotate(180deg);
  }
  .panel {
    display: grid;
    gap: 10px;
    padding: 2px 0 14px;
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
