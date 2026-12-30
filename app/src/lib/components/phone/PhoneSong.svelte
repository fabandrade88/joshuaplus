<script lang="ts">
  // An open song. One part of the screen shows at a time: the instruments,
  // what helps to practise, or the recordings. The player stays below them,
  // and what is done once in a while is behind the two buttons at the top.
  import { onMount, untrack } from "svelte";
  import { app } from "../../app.svelte";
  import { camera } from "../../camera.svelte";
  import { formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { practice } from "../../practice.svelte";
  import { SONG_PARTS, songScreen } from "../../songScreen.svelte";
  import Icon from "../Icon.svelte";
  import EngineDownload from "./EngineDownload.svelte";
  import PhoneActive from "./PhoneActive.svelte";
  import PhoneExport from "./PhoneExport.svelte";
  import PhoneGuide from "./PhoneGuide.svelte";
  import PhoneMix from "./PhoneMix.svelte";
  import PhoneNext from "./PhoneNext.svelte";
  import PhonePractice from "./PhonePractice.svelte";
  import PhoneRecorder from "./PhoneRecorder.svelte";
  import PhoneSheet from "./PhoneSheet.svelte";
  import PhoneSongMenu from "./PhoneSongMenu.svelte";
  import PhoneTakes from "./PhoneTakes.svelte";

  const NAMES = { mix: "phone.mix.instruments", practice: "phone.practice.title", takes: "phone.record.title" } as const;

  const project = $derived(app.song?.project);
  const playing = $derived(app.transport.playing || app.transport.countingIn);

  const separated = $derived(!!project && app.isSeparated(project));
  const separation = $derived(project && app.separationOf(project.id));
  const waiting = $derived(!!project && app.isAwaitingEngine(project.id));
  const percent = $derived(Math.round((separation?.progress ?? 0) * 100));

  let sharing = $state(false);
  let menu = $state(false);

  /** Where the finger is while it drags the position. */
  let dragged = $state<number | null>(null);
  const position = $derived(dragged ?? app.transport.positionSecs);
  const share = (secs: number) => (project && project.durationSecs > 0 ? (secs / project.durationSecs) * 100 : 0);

  onMount(() => {
    songScreen.showing = true;
    return () => (songScreen.showing = false);
  });

  // Each part of the screen begins at its top.
  let page = $state<HTMLElement>();
  $effect(() => {
    void songScreen.part;
    page?.scrollTo({ top: 0 });
    document.getElementById(`part-${songScreen.part}`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  // The song with other takes, or another song.
  $effect(() => {
    void app.song;
    void takes.refresh();
  });

  // Chords follow the song and its tempo.
  $effect(() => {
    void [project?.id, project?.analysis];
    untrack(() => app.syncGuides());
  });

  /** As in any row of tabs, the arrow keys go from one to the next. */
  function move(e: KeyboardEvent): void {
    const by = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    const to = SONG_PARTS[SONG_PARTS.indexOf(songScreen.part) + by];
    if (by === 0 || !to) return;
    e.preventDefault();
    songScreen.part = to;
    document.getElementById(`part-${to}`)?.focus();
  }
</script>

{#if project}
  <header>
    <button data-back class="icon" aria-label={i18n.t("phone.back")} disabled={app.songHeld} onclick={() => app.backFromSong()}><Icon name="back" size={24} /></button>
    <div class="title">
      <h1>{project.title}</h1>
      <span class="sub about tabular">{[project.metadata?.artist, practice.tempoText].filter(Boolean).join(" · ")}</span>
    </div>
    <button class="icon" aria-label={i18n.t("phone.export.title")} disabled={app.songHeld} onclick={() => (sharing = true)}><Icon name="export" size={22} /></button>
    <button class="icon" aria-label={i18n.t("phone.menu")} disabled={app.songHeld} onclick={() => (menu = true)}><Icon name="more" size={24} /></button>
  </header>
  <PhoneNext />

  <div class="tabs" role="tablist" aria-label={project.title}>
    {#each SONG_PARTS as part (part)}
      {@const on = songScreen.part === part}
      <button id={`part-${part}`} role="tab" aria-selected={on} aria-controls="part" tabindex={on ? 0 : -1} onkeydown={move} onclick={() => (songScreen.part = part)}>
        <span>{i18n.t(NAMES[part])}</span>{#if part === "takes" && takes.list.length > 0}<span class="count tabular">{takes.list.length}</span>{/if}
      </button>
    {/each}
  </div>

  <div class="scroll" id="part" role="tabpanel" aria-labelledby={`part-${songScreen.part}`} bind:this={page}>
    {#if songScreen.part === "practice"}
      <PhonePractice />
    {:else if songScreen.part === "takes"}
      <PhoneTakes />
    {:else}
      {#if app.instrumentsReady}
        <section class="card">
          <p>{i18n.t("phone.ready")}</p>
          <button class="action" disabled={app.loadingId !== null || app.songHeld} onclick={() => app.reopenSong(playing)}>{i18n.t("phone.useNow")}</button>
        </section>
      {:else if !separated}
        <EngineDownload />
        <section class="card">
          {#if separation?.status === "running"}
            <div class="row">
              <p class="tabular">{i18n.t("stage.separating")} · {percent}%</p>
              <button class="icon" aria-label={i18n.t("jobs.cancel")} onclick={() => app.cancelJob(separation.id)}><Icon name="close" size={20} /></button>
            </div>
            <div class="bar" role="progressbar" aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100" aria-label={i18n.t("stage.separating")}>
              <span style={`width:${percent}%`}></span>
            </div>
            <p class="sub">{i18n.t("phone.keepOpen")}</p>
          {:else if separation}
            <div class="row">
              <p>{i18n.t("jobs.queued")}</p>
              <button class="icon" aria-label={i18n.t("jobs.cancel")} onclick={() => app.cancelJob(separation.id)}><Icon name="close" size={20} /></button>
            </div>
          {:else if waiting}
            <p>{i18n.t("jobs.queued")}</p>
          {:else if app.separationsFull}
            <p>{app.separationsFullText()}</p>
          {:else}
            <p>{i18n.t("phone.separateBody")}</p>
            <button class="action" onclick={() => app.separateSong(project.id)}>{i18n.t("phone.separateAll")}</button>
          {/if}
        </section>
      {/if}
      <PhoneMix />
    {/if}
  </div>

  {#if app.toast}<p class="toast" role="status">{app.toast}</p>{/if}
  {#if takes.notice}
    <div class="notice" role="alert">
      <p>{takes.notice}</p>
      <button class="icon" aria-label={i18n.t("common.close")} onclick={() => (takes.notice = null)}><Icon name="close" size={20} /></button>
    </div>
  {/if}
  <PhoneActive onexport={() => (sharing = true)} />
  <PhoneGuide />
  {#if takes.phase !== "idle"}
    <PhoneRecorder />
  {:else}
    <footer>
      <div class="position">
        <input
          type="range"
          min="0"
          max={project.durationSecs}
          step="0.1"
          value={position}
          disabled={!app.canPlay}
          aria-label={i18n.t("phone.position")}
          aria-valuetext={formatTime(position)}
          style={`--pct:${share(position)}%`}
          oninput={(e) => (dragged = Number(e.currentTarget.value))}
          onchange={(e) => {
            void app.seek(Number(e.currentTarget.value));
            dragged = null;
          }}
        />
        {#if app.loop && app.loopEnabled}
          <span class="part" style={`left:${share(app.loop.start)}%;width:${share(app.loop.end) - share(app.loop.start)}%`}></span>
        {/if}
      </div>
      <div class="controls">
        <span class="sub tabular">{formatTime(position)}</span>
        <button class="icon" aria-label={i18n.t("transport.toStart")} disabled={!app.canPlay} onclick={() => app.seek(0)}>
          <Icon name="toStart" size={24} />
        </button>
        <button class="play" aria-label={playing ? i18n.t("transport.pause") : i18n.t("transport.play")} disabled={!app.canPlay} onclick={() => app.togglePlay()}>
          <Icon name={playing ? "pause" : "play"} size={30} fill />
        </button>
        <button class="icon record" aria-label={i18n.t("phone.record.start")} disabled={!takes.canRecord || app.exportProgress !== null} onclick={() => takes.start()}>
          <Icon name="record" size={28} fill />
        </button>
        <button class="icon" aria-label={i18n.t("phone.camera.open")} disabled={!takes.canRecord || app.exportProgress !== null} onclick={() => camera.show()}>
          <Icon name="video" size={26} />
        </button>
        <span class="sub tabular end">{formatTime(project.durationSecs)}</span>
      </div>
    </footer>
  {/if}

  {#if sharing}
    <PhoneSheet title={i18n.t("phone.export.title")} onclose={() => (sharing = false)}><PhoneExport songId={project.id} /></PhoneSheet>
  {/if}
  {#if menu}<PhoneSongMenu {project} onclose={() => (menu = false)} />{/if}
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px 4px;
  }
  .title {
    flex: 1;
    min-width: 0;
  }
  h1 {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-title);
    font-weight: 600;
  }
  .sub {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .about {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    color: var(--text);
  }
  .tabs {
    display: flex;
    padding: 0 8px;
    overflow-x: auto; /* with very large text */
    border-bottom: 1px solid var(--line-strong);
  }
  .tabs button {
    /* As wide as their words need, so that the longest fits a small phone. */
    flex: 1 0 auto;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 48px;
    padding: 2px 6px 0;
    border-bottom: 2px solid transparent;
    color: var(--text-dim);
    font-size: min(var(--fs-body), 3.9vw);
    font-weight: 500;
  }
  .tabs [aria-selected="true"] {
    border-color: var(--accent);
    color: var(--text);
  }
  .count {
    color: var(--text-dim);
    font-size: var(--fs-small);
    font-weight: 400;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 16px 16px;
  }
  input {
    display: block;
    width: 100%;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 12px 0 8px;
    padding: 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
  }
  .card p {
    margin: 0;
    line-height: 1.5;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 44px;
  }
  .bar {
    height: 4px;
    background: var(--line-strong);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .action {
    min-height: 48px;
    padding: 8px 16px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .action:active {
    background: var(--accent-strong);
  }
  footer {
    padding: 4px 16px calc(12px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--line-strong);
    background: var(--bg-raised);
  }
  .position {
    position: relative;
  }
  /* The part that repeats, below the line of the position. */
  .part {
    position: absolute;
    bottom: 10px;
    height: 3px;
    background: var(--accent);
    pointer-events: none;
  }
  .controls {
    display: grid;
    grid-template-columns: 1fr 44px auto 44px 44px 1fr;
    align-items: center;
    /* From 320 px (room for "12:34" on both sides) to 375 px. */
    gap: clamp(4px, 14.5vw - 42px, 12px);
  }
  .end {
    text-align: right;
  }
  .record {
    color: var(--danger);
  }
  .toast {
    margin: 0;
    padding: 12px 16px;
    border-top: 1px solid var(--accent);
    background: var(--bg-panel);
    line-height: 1.5;
  }
  .notice {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 12px 6px 12px 16px;
    border-top: 1px solid var(--accent);
    background: var(--bg-panel);
  }
  .notice p {
    flex: 1;
    min-width: 0;
    margin: 0;
    line-height: 1.5;
  }
  .notice .icon {
    margin-top: -10px;
  }
  .play {
    display: grid;
    place-items: center;
    width: clamp(52px, 22vw - 18px, 64px);
    height: 64px;
    border-radius: var(--radius-l);
    background: var(--accent);
    color: var(--accent-ink);
  }
  .play:active {
    background: var(--accent-strong);
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
