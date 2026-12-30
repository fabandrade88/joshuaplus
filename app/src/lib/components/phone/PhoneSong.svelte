<script lang="ts">
  import { confirm } from "@tauri-apps/plugin-dialog";
  import { app } from "../../app.svelte";
  import { camera } from "../../camera.svelte";
  import { MAX_CLICK_DB, MAX_DB, dbToFader, faderToDb, formatBpm, formatDb, formatSize, formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { STEM_COLORS, stemLabelKey } from "../../stems";
  import type { StemKind, TakeSettings } from "../../types";
  import Icon from "../Icon.svelte";
  import StemIcon from "../StemIcon.svelte";
  import EngineDownload from "./EngineDownload.svelte";
  import PhoneExport from "./PhoneExport.svelte";
  import PhoneRecorder from "./PhoneRecorder.svelte";
  import PhoneTakes from "./PhoneTakes.svelte";

  const project = $derived(app.song?.project);
  const playing = $derived(app.transport.playing || app.transport.countingIn);
  const anySolo = $derived(!!project?.tracks.some((t) => t.solo));

  const separated = $derived(!!project && app.isSeparated(project));
  const separation = $derived(project && app.separationOf(project.id));
  const waiting = $derived(!!project && app.isAwaitingEngine(project.id));
  const percent = $derived(Math.round((separation?.progress ?? 0) * 100));
  const stemsBytes = $derived(app.songs.find((s) => s.id === project?.id)?.stemsBytes ?? 0);

  /** Where the finger is while it drags the position. */
  let dragged = $state<number | null>(null);
  const position = $derived(dragged ?? app.transport.positionSecs);

  async function remove(): Promise<void> {
    if (!project) return;
    const { id, title } = project;
    const n = takes.countOf(id);
    const question = n > 0 ? i18n.t("phone.takes.deleteSong", { title, n }) : i18n.t("song.deleteConfirm", { title });
    if (await confirm(question, { kind: "warning" })) await app.deleteSong(id);
  }
</script>

{#snippet channel(
  kind: StemKind | "metronome" | "take",
  name: string,
  gainDb: number,
  muted: boolean,
  silenced: boolean,
  onchange: (patch: { gainDb?: number; muted?: boolean }) => void,
  solo?: { on: boolean; toggle: () => void },
)}
  {@const color = kind === "take" ? "var(--accent)" : STEM_COLORS[kind]}
  {@const max = kind === "metronome" ? MAX_CLICK_DB : MAX_DB}
  <li class:off={muted || silenced} style={`--c:${color}`}>
    <span class="stem"><StemIcon {kind} size={20} /></span>
    <div class="level">
      <span class="name"><span class="label">{name}</span><span class="db tabular">{formatDb(gainDb)}</span></span>
      <input
        type="range"
        min="0"
        max="1"
        step="0.005"
        value={dbToFader(gainDb, max)}
        aria-label={`${name} · ${i18n.t("track.volume")}`}
        aria-valuetext={`${formatDb(gainDb)} dB`}
        style={`--fill:${color};--pct:${dbToFader(gainDb, max) * 100}%`}
        oninput={(e) => onchange({ gainDb: faderToDb(Number(e.currentTarget.value), max) })}
      />
    </div>
    <button class="toggle" class:muted aria-pressed={muted} aria-label={`${name} · ${i18n.t("track.mute")}`} onclick={() => onchange({ muted: !muted })}>
      M
    </button>
    {#if solo}
      <button class="toggle" class:solo={solo.on} aria-pressed={solo.on} aria-label={`${name} · ${i18n.t("track.solo")}`} onclick={solo.toggle}>S</button>
    {/if}
  </li>
{/snippet}

{#snippet takeChannel(take: TakeSettings)}
  {@render channel("take", take.name, take.gainDb, take.muted, false, (patch) => void app.updateTake(take.id, patch))}
{/snippet}

{#if project}
  <header>
    <button class="icon" aria-label={i18n.t("phone.back")} disabled={app.songHeld} onclick={() => app.goHome()}><Icon name="back" size={24} /></button>
    <div class="title">
      <h1>{project.title}</h1>
      <span class="sub tabular">{[project.metadata?.artist, `${formatBpm(project.analysis.bpm)} BPM`].filter(Boolean).join(" · ")}</span>
    </div>
  </header>

  <div class="scroll">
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
        {:else}
          <p>{i18n.t("phone.separateBody")}</p>
          <button class="action" onclick={() => app.separateSong(project.id)}>{i18n.t("phone.separateAll")}</button>
        {/if}
      </section>
    {/if}
    <PhoneTakes channel={takeChannel} />
    <ul>
      {#each project.tracks as t, i (t.file)}
        {@render channel(
          t.stem,
          separated ? i18n.t(stemLabelKey(t.stem)) : i18n.t("phone.wholeSong"),
          t.gainDb,
          t.muted,
          anySolo && !t.solo,
          (patch) => void app.updateTrack(i, patch),
          separated ? { on: t.solo, toggle: () => void app.updateTrack(i, { solo: !t.solo }) } : undefined,
        )}
      {/each}
      {@render channel(
        "metronome",
        i18n.t("stem.metronome"),
        project.metronome.gainDb,
        project.metronome.muted,
        false,
        (patch) => void app.updateMetronome(patch),
      )}
    </ul>
    <PhoneExport songId={project.id} />
    {#if separated && stemsBytes > 0}
      <button class="free" disabled={app.loadingId !== null || app.songHeld || app.exportProgress !== null} onclick={() => app.freeSongSpace(project.id, project.title)}>
        <Icon name="folder" size={18} />{i18n.t("phone.free", { size: formatSize(stemsBytes, i18n.locale) })}
      </button>
    {/if}
    <button class="delete" disabled={app.songHeld || app.exportProgress !== null} onclick={remove}><Icon name="trash" size={18} />{i18n.t("song.delete")}</button>
  </div>

  {#if takes.notice}
    <div class="notice" role="alert">
      <p>{takes.notice}</p>
      <button class="icon" aria-label={i18n.t("common.close")} onclick={() => (takes.notice = null)}><Icon name="close" size={20} /></button>
    </div>
  {/if}
  {#if takes.phase !== "idle"}
    <PhoneRecorder />
  {:else}
    <footer>
      <input
        type="range"
        min="0"
        max={project.durationSecs}
        step="0.1"
        value={position}
        disabled={!app.canPlay}
        aria-label={i18n.t("phone.position")}
        aria-valuetext={formatTime(position)}
        style={`--pct:${project.durationSecs > 0 ? (position / project.durationSecs) * 100 : 0}%`}
        oninput={(e) => (dragged = Number(e.currentTarget.value))}
        onchange={(e) => {
          void app.seek(Number(e.currentTarget.value));
          dragged = null;
        }}
      />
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
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px 16px 8px 4px;
    border-bottom: 1px solid var(--line);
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
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    color: var(--text);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 16px 16px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 72px;
    padding: 6px 0;
    border-bottom: 1px solid var(--line);
  }
  .stem {
    flex: none;
    width: 28px;
    color: var(--c);
  }
  .level {
    flex: 1;
    min-width: 0;
  }
  .name {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-weight: 500;
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .db {
    flex: none;
    color: var(--text-dim);
    font-size: var(--fs-small);
    font-weight: 400;
  }
  .off .stem,
  .off .name {
    opacity: 0.55;
  }
  .toggle {
    flex: none;
    width: 44px;
    height: 44px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--text-dim);
    font-weight: 600;
  }
  .toggle.muted {
    background: var(--danger);
    border-color: var(--danger);
    color: var(--accent-ink);
  }
  .toggle.solo {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  input {
    display: block;
    width: 100%;
  }
  .free,
  .delete {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    margin-top: 8px;
  }
  .delete {
    color: var(--danger);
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
  .controls {
    display: grid;
    grid-template-columns: 1fr 44px 64px 44px 44px 1fr;
    align-items: center;
    gap: 12px;
  }
  .end {
    text-align: right;
  }
  .record {
    color: var(--danger);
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
    width: 64px;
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
