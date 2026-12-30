<script lang="ts">
  import { app } from "../../app.svelte";
  import { formatBpm, formatSize, formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/en";
  import type { JobUpdate, SongSummary } from "../../types";
  import Icon from "../Icon.svelte";
  import EngineDownload from "./EngineDownload.svelte";
  import LeftRecordings from "./LeftRecordings.svelte";
  import WavStems from "../WavStems.svelte";
  import Logo from "../Logo.svelte";

  /** Separations show on their song; only a failed one needs a card. */
  const cards = $derived(app.jobs.filter((j) => j.kind === "import" || j.status === "failed"));
  const stemsBytes = $derived(app.songs.reduce((sum, s) => sum + (s.stemsBytes ?? 0), 0));

  const report = $derived(app.lastReport?.report);
  const reportTitle = $derived(app.songs.find((s) => s.id === app.lastReport?.songId)?.title ?? app.lastReport?.fileName);
  const oneDecimal = (n: number) =>
    new Intl.NumberFormat(i18n.locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(n);

  function jobText(job: JobUpdate): string {
    if (job.status === "failed") return i18n.error(job.error?.code);
    if (job.status === "cancelled") return i18n.t("jobs.cancelled");
    if (job.status === "done") return i18n.t("jobs.done");
    if (!job.stage || job.status === "queued") return i18n.t("jobs.queued");
    const stage = i18n.t(`stage.${job.stage}` as MessageKey);
    return job.stage === "separating" ? `${stage} · ${Math.round(job.progress * 100)}%` : stage;
  }

  function songText(song: SongSummary, separation: JobUpdate | undefined): string {
    if (app.loadingId === song.id) return i18n.t("song.loading");
    if (separation) return jobText(separation);
    if (app.isAwaitingEngine(song.id)) return i18n.t("jobs.queued");
    return [song.artist, formatTime(song.durationSecs), `${formatBpm(song.bpm)} BPM`].filter(Boolean).join(" · ");
  }
</script>

<header>
  <Logo />
  <button class="icon" aria-label={i18n.t("phone.about")} onclick={() => (app.view = { kind: "about" })}>
    <Icon name="help" size={22} />
  </button>
</header>

<div class="scroll">
  <button class="action" onclick={() => app.pickSongs()}><Icon name="plus" size={20} />{i18n.t("phone.import")}</button>
  <EngineDownload />
  <LeftRecordings />

  {#each cards as job (job.id)}
    {@const active = job.status === "queued" || job.status === "running"}
    <section class="card" class:failed={job.status === "failed"}>
      <div class="row">
        <div class="text">
          <span class="name">{job.fileName}</span>
          <span class="sub tabular">{jobText(job)}</span>
        </div>
        <button
          class="icon"
          aria-label={active ? i18n.t("jobs.cancel") : i18n.t("jobs.dismiss")}
          onclick={() => (active ? app.cancelJob(job.id) : app.dismissJob(job.id))}><Icon name="close" size={20} /></button
        >
      </div>
      {#if job.status === "running"}
        <div class="bar"><div style={`width:${job.progress * 100}%`}></div></div>
      {/if}
    </section>
  {/each}
  {#if app.importing}<p class="hint">{i18n.t("phone.keepOpen")}</p>{/if}

  {#if report && report.separatingSecs > 0}
    <section class="card" aria-labelledby="report-title">
      <h2 id="report-title">{i18n.t("phone.report")}</h2>
      <p class="name">{reportTitle}</p>
      <p class="sub tabular">
        {i18n.t("phone.reportTime", {
          song: formatTime(report.songSecs),
          time: formatTime(report.separatingSecs),
          x: oneDecimal(report.songSecs / report.separatingSecs),
        })}
      </p>
      {#if report.peakMemoryMb}
        <p class="sub tabular">{i18n.t("phone.reportMemory", { gb: oneDecimal(report.peakMemoryMb / 1000) })}</p>
      {/if}
    </section>
  {/if}

  <div class="list-title">
    <h2>{i18n.t("phone.songs")}</h2>
    {#if stemsBytes > 0}
      <span class="sub tabular">{i18n.t("phone.stemsSpace", { size: formatSize(stemsBytes, i18n.locale) })}</span>
    {/if}
  </div>
  <WavStems action="plain" />
  {#if app.songs.length === 0}
    <p class="hint">{i18n.t("phone.empty")}</p>
  {:else}
    <ul>
      {#each app.songs as song (song.id)}
        {@const separation = app.separationOf(song.id)}
        <li>
          <button class="song" disabled={app.loadingId !== null} aria-busy={app.loadingId === song.id} onclick={() => app.openSong(song.id)}>
            <span class="art">{#if song.cover}<img src={song.cover} alt="" />{:else}<Icon name="music" size={20} />{/if}</span>
            <span class="text">
              <span class="name">{song.title}</span>
              <span class="sub tabular">{songText(song, separation)}</span>
              {#if separation?.status === "running"}
                <span class="bar"><span style={`width:${separation.progress * 100}%`}></span></span>
              {/if}
            </span>
          </button>
          {#if separation}
            <button class="icon" aria-label={`${song.title} · ${i18n.t("jobs.cancel")}`} onclick={() => app.cancelJob(separation.id)}>
              <Icon name="close" size={20} />
            </button>
          {:else if !app.isSeparated(song) && !app.isAwaitingEngine(song.id)}
            <button class="separate" aria-label={`${song.title} · ${i18n.t("phone.separateAll")}`} onclick={() => app.separateSong(song.id)}>
              {i18n.t("phone.separate")}
            </button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 8px 8px 16px;
    border-bottom: 1px solid var(--line);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 16px 16px calc(24px + env(safe-area-inset-bottom));
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .scroll > * {
    flex-shrink: 0;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
  }
  .card.failed {
    border-color: var(--danger);
  }
  h2 {
    margin: 0;
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .list-title {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 2px 12px;
    margin-top: 8px;
    color: var(--text-dim);
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .action {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    min-height: 52px;
    padding: 8px 16px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .action:active {
    background: var(--accent-strong);
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    color: var(--text-dim);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .sub,
  .hint {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .bar {
    height: 4px;
    background: var(--line-strong);
  }
  .bar div,
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .text .bar {
    display: block;
    margin-top: 4px;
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
    border-top: 1px solid var(--line);
  }
  .separate {
    flex: none;
    min-width: 44px;
    min-height: 44px;
    padding: 0 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--accent);
    font-weight: 600;
  }
  .separate:active {
    background: var(--bg-hover);
  }
  .song {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: 1;
    min-width: 0;
    min-height: 64px;
    padding: 8px 0;
    text-align: left;
  }
  .song:active {
    background: var(--bg-hover);
  }
  .art {
    display: grid;
    place-items: center;
    flex: none;
    width: 48px;
    height: 48px;
    background: var(--bg-active);
    color: var(--text-dim);
  }
  .art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
