<script lang="ts">
  import { confirm } from "@tauri-apps/plugin-dialog";
  import { untrack } from "svelte";
  import { app } from "../../app.svelte";
  import { camera } from "../../camera.svelte";
  import { formatSize, formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { panExtra } from "../../phoneMix";
  import { takes } from "../../phoneTakes.svelte";
  import { practice } from "../../practice.svelte";
  import { STEM_COLORS, stemLabelKey } from "../../stems";
  import Icon from "../Icon.svelte";
  import EngineDownload from "./EngineDownload.svelte";
  import PhoneChannel from "./PhoneChannel.svelte";
  import PhoneClick from "./PhoneClick.svelte";
  import PhoneExport from "./PhoneExport.svelte";
  import PhoneGuide from "./PhoneGuide.svelte";
  import PhoneListSelect from "./PhoneListSelect.svelte";
  import PhoneNext from "./PhoneNext.svelte";
  import PhonePractice from "./PhonePractice.svelte";
  import PhoneRecorder from "./PhoneRecorder.svelte";
  import PhoneTakes from "./PhoneTakes.svelte";

  const project = $derived(app.song?.project);
  const playing = $derived(app.transport.playing || app.transport.countingIn);
  const anySolo = $derived(!!project?.tracks.some((t) => t.solo));

  /** A recording plays with the song. */
  const recorded = $derived((project?.takes?.length ?? 0) > 0);

  const separated = $derived(!!project && app.isSeparated(project));
  const separation = $derived(project && app.separationOf(project.id));
  const waiting = $derived(!!project && app.isAwaitingEngine(project.id));
  const percent = $derived(Math.round((separation?.progress ?? 0) * 100));
  const stemsBytes = $derived(app.songs.find((s) => s.id === project?.id)?.stemsBytes ?? 0);

  /** Where the finger is while it drags the position. */
  let dragged = $state<number | null>(null);
  const position = $derived(dragged ?? app.transport.positionSecs);

  // Chords follow the song and its tempo.
  $effect(() => {
    void [project?.id, project?.analysis];
    untrack(() => app.syncGuides());
  });

  async function resetMix(): Promise<void> {
    const sure = await confirm(i18n.t("mix.resetConfirm"), { okLabel: i18n.t("mix.reset"), cancelLabel: i18n.t("common.cancel") });
    if (sure) await app.resetMix(true);
  }

  /** The new name of the song while it is typed. */
  let newTitle = $state<string | null>(null);
  async function rename(): Promise<void> {
    const title = newTitle?.trim();
    newTitle = null;
    if (project && title && title !== project.title) await app.renameSong(project.id, title);
  }

  async function remove(): Promise<void> {
    if (!project) return;
    const { id, title } = project;
    const n = takes.countOf(id);
    const question = n > 0 ? i18n.t("phone.takes.deleteSong", { title, n }) : i18n.t("song.deleteConfirm", { title });
    if (await confirm(question, { kind: "warning" })) await app.deleteSong(id);
  }
</script>

{#snippet track(i: number)}
  {@const t = project?.tracks[i]}
  {#if t}
    <PhoneChannel
      kind={t.stem}
      name={separated ? i18n.t(stemLabelKey(t.stem)) : i18n.t("phone.wholeSong")}
      color={STEM_COLORS[t.stem]}
      gainDb={t.gainDb}
      muted={t.muted}
      silenced={anySolo && !t.solo}
      solo={separated ? { on: t.solo, toggle: () => void app.updateTrack(i, { solo: !t.solo }) } : undefined}
      extras={[panExtra(t.pan, (pan) => void app.updateTrack(i, { pan }))]}
      onchange={(patch) => void app.updateTrack(i, patch)}
    />
  {/if}
{/snippet}

<!-- Without separation the only track is the song. -->
{#snippet wholeSong()}
  {#if project && !separated}
    {@render track(0)}
  {:else if project}
    <PhoneChannel
      kind="song"
      name={i18n.t("console.song")}
      color="var(--text)"
      gainDb={project.songGainDb ?? 0}
      muted={project.songMuted ?? false}
      onchange={(patch) => void app.updateSongBus(patch.gainDb ?? null, patch.muted ?? null)}
    />
  {/if}
{/snippet}

{#if project}
  <header>
    <button data-back class="icon" aria-label={i18n.t("phone.back")} disabled={app.songHeld} onclick={() => app.backFromSong()}><Icon name="back" size={24} /></button>
    <div class="title">
      <h1>{project.title}</h1>
      <span class="sub tabular">{[project.metadata?.artist, practice.tempoText, practice.text].filter(Boolean).join(" · ")}</span>
    </div>
  </header>
  <PhoneNext />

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
        {:else if app.separationsFull}
          <p>{app.separationsFullText()}</p>
        {:else}
          <p>{i18n.t("phone.separateBody")}</p>
          <button class="action" onclick={() => app.separateSong(project.id)}>{i18n.t("phone.separateAll")}</button>
        {/if}
      </section>
    {/if}
    <PhoneTakes song={wholeSong} />
    {#if separated}<h2>{i18n.t("phone.mix.instruments")}</h2>{/if}
    <ul>
      {#if !recorded}{@render wholeSong()}{/if}
      {#if separated}
        {#each project.tracks as t, i (t.file)}{@render track(i)}{/each}
      {/if}
      <PhoneChannel
        kind="master"
        name={i18n.t("console.master")}
        color="var(--text)"
        gainDb={project.masterGainDb}
        onchange={(patch) => patch.gainDb !== undefined && void app.setMasterGain(patch.gainDb)}
      />
    </ul>
    <button class="free" onclick={resetMix}><Icon name="reset" size={18} />{i18n.t("mix.reset")}</button>
    <PhoneClick />
    <PhonePractice />
    <PhoneExport songId={project.id} />
    {#if separated && stemsBytes > 0}
      <button class="free" disabled={app.loadingId !== null || app.songHeld || app.exportProgress !== null} onclick={() => app.freeSongSpace(project.id, project.title)}>
        <Icon name="folder" size={18} />{i18n.t("phone.free", { size: formatSize(stemsBytes, i18n.locale) })}
      </button>
    {/if}
    <PhoneListSelect id={project.id} folder={project.folder} />
    {#if newTitle !== null}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void rename();
        }}
      >
        <input class="text-field" type="text" maxlength="200" aria-label={i18n.t("song.rename")} bind:value={newTitle} />
        <button class="save" type="submit">{i18n.t("guide.save")}</button>
      </form>
    {:else}
      <button class="free" disabled={app.songHeld} onclick={() => (newTitle = project.title)}><Icon name="edit" size={18} />{i18n.t("song.rename")}</button>
    {/if}
    <button class="delete" disabled={app.songHeld || app.exportProgress !== null} onclick={remove}><Icon name="trash" size={18} />{i18n.t("song.delete")}</button>
  </div>

  {#if takes.notice}
    <div class="notice" role="alert">
      <p>{takes.notice}</p>
      <button class="icon" aria-label={i18n.t("common.close")} onclick={() => (takes.notice = null)}><Icon name="close" size={20} /></button>
    </div>
  {/if}
  <PhoneGuide />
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
  h2 {
    margin: 16px 0 0;
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  form {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }
  .text-field {
    flex: 1;
    min-width: 0;
    min-height: 44px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg);
    font-family: inherit;
    font-size: 16px; /* smaller text makes iOS zoom into the field */
  }
  .save {
    min-height: 44px;
    padding: 6px 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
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
