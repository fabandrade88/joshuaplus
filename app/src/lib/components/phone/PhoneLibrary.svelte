<script lang="ts">
  import { onMount, tick } from "svelte";
  import { app } from "../../app.svelte";
  import { catalog } from "../../catalog.svelte";
  import { formatSize, formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { lists } from "../../lists.svelte";
  import { jobText, songText } from "../../songText";
  import Icon from "../Icon.svelte";
  import CatalogFolder from "./CatalogFolder.svelte";
  import EngineDownload from "./EngineDownload.svelte";
  import LeftRecordings from "./LeftRecordings.svelte";
  import PhoneLists from "./PhoneLists.svelte";
  import WavStems from "../WavStems.svelte";
  import Logo from "../Logo.svelte";

  /** Separations and songs of a folder show on their song; only a failed
   *  separation needs a card. */
  const cards = $derived(app.jobs.filter((j) => j.kind === "import" || (j.kind === "separation" && j.status === "failed")));
  const working = $derived(app.jobs.some((j) => j.kind !== "folderImport" && (j.status === "queued" || j.status === "running")));
  const stemsBytes = $derived(app.songs.reduce((sum, s) => sum + (s.stemsBytes ?? 0), 0));
  /** How many songs are separated, of how many, and what they take. */
  const separatedText = $derived.by(() => {
    if (app.separatedCount === 0) return "";
    const max = app.info?.limits.separatedSongs ?? null;
    const n = app.separatedCount;
    const count = max === null ? i18n.t("phone.separatedCount", { n }) : i18n.t("phone.limit.count", { n, max });
    return stemsBytes > 0 ? `${count} · ${formatSize(stemsBytes, i18n.locale)}` : count;
  });

  const report = $derived(app.lastReport?.report);
  const reportTitle = $derived(app.songs.find((s) => s.id === app.lastReport?.songId)?.title ?? app.lastReport?.fileName);
  const oneDecimal = (n: number) =>
    new Intl.NumberFormat(i18n.locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(n);

  const searching = $derived(catalog.query.trim() !== "");
  const folders = $derived(searching ? catalog.folders.filter((f) => catalog.found(f).length > 0) : catalog.folders);

  let scroller = $state<HTMLElement>();
  let searchTop = $state<HTMLElement>();

  // Songs that come, go or are deleted change what a folder still offers.
  $effect(() => {
    if (app.songs) void catalog.refresh();
  });

  // Back from a song, the library is where the user left it.
  onMount(() => {
    const box = scroller;
    void tick().then(() => box?.scrollTo(0, catalog.scrollTop));
    const remember = () => (catalog.scrollTop = box?.scrollTop ?? 0);
    box?.addEventListener("scroll", remember, { passive: true });
    return () => catalog.leave();
  });

  /** The results start right below the search field. */
  function showResults(): void {
    if (scroller && searchTop) scroller.scrollTop = Math.min(scroller.scrollTop, searchTop.offsetTop);
  }
</script>

<header>
  <Logo />
  <button class="help" onclick={() => (app.view = { kind: "help" })}><Icon name="help" size={18} />{i18n.t("phone.help.title")}</button>
</header>

<div class="scroll" bind:this={scroller}>
  <div class="content">
    <div class="actions">
      <button class="action" onclick={() => app.pickSongs()}><Icon name="plus" size={20} />{i18n.t("phone.import")}</button>
      <button class="action second" disabled={catalog.adding} onclick={() => catalog.add()}>
        <Icon name="folder" size={20} />{i18n.t(catalog.adding ? "phone.catalog.reading" : "phone.catalog.add")}
      </button>
    </div>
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
    {#if working}<p class="hint">{i18n.t("phone.keepOpen")}</p>{/if}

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

    {#if catalog.searchable}
      <div bind:this={searchTop}></div>
      <input
        class="search"
        type="search"
        placeholder={i18n.t("phone.catalog.search")}
        aria-label={i18n.t("phone.catalog.search")}
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        enterkeyhint="search"
        bind:value={catalog.query}
        oninput={showResults}
        onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />
    {/if}

    {#if !searching}
      {#if app.songs.length > 0 || app.folders.length > 0}<PhoneLists />{/if}
      <div class="list-title">
        <h2>{i18n.t("phone.songs")}</h2>
        {#if separatedText}
          <span class="sub tabular">{separatedText}</span>
        {/if}
      </div>
      <WavStems action="plain" />
    {/if}
    {#if searching && catalog.songs.length === 0 && folders.length === 0}
      <p class="hint">{i18n.t("phone.catalog.noMatch", { q: catalog.query.trim() })}</p>
    {:else if app.songs.length === 0 && !searching}
      <p class="hint">{i18n.t("phone.empty")}</p>
      <button class="first" onclick={() => (app.view = { kind: "help", topic: "start" })}>
        <Icon name="play" size={20} /><span>{i18n.t("phone.help.first")}</span><span class="arrow"><Icon name="back" size={18} /></span>
      </button>
    {:else if catalog.songs.length > 0}
      <ul>
        {#each catalog.songs as song (song.id)}
          {@const separation = app.separationOf(song.id)}
          <li>
            <button class="song" disabled={app.loadingId !== null} aria-busy={app.loadingId === song.id} onclick={() => lists.open(song.id)}>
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

    {#each folders as folder (folder.id)}
      <CatalogFolder {folder} {scroller} />
    {/each}
  </div>
</div>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 8px 8px 16px;
    border-bottom: 1px solid var(--line);
  }
  /* With very large type the button gets two lines, once the name cannot get
     any narrower. */
  header > :global(:first-child) {
    flex-shrink: 1000;
  }
  /* The guide's button takes the room of the line below the name. */
  @media (max-width: 359px) {
    header :global(.tag) {
      display: none;
    }
  }
  .scroll {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-anchor: none; /* the lists place their rows themselves */
  }
  .content {
    padding: 16px 16px calc(24px + env(safe-area-inset-bottom));
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 12px;
  }
  /* Within reach however far down a long folder is scrolled. */
  .search {
    position: sticky;
    top: 0;
    z-index: 1;
    width: 100%;
    min-height: 48px;
    margin: 0;
    padding: 0 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-emph); /* the iPhone zooms in on smaller text */
    -webkit-appearance: none;
    appearance: none;
    -webkit-user-select: text;
    user-select: text;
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
    flex: 1 1 auto;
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
  .action.second {
    border: 1px solid var(--line-strong);
    background: none;
    color: var(--accent);
  }
  .action.second:active {
    background: var(--bg-hover);
  }
  .help {
    display: flex;
    align-items: center;
    text-align: left;
    gap: 8px;
    min-height: 44px;
    padding: 0 8px;
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .help:active,
  .first:active {
    background: var(--bg-hover);
  }
  .first {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 52px;
    padding: 8px 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    color: var(--accent);
    text-align: left;
  }
  .first span:first-of-type {
    flex: 1;
  }
  .arrow {
    display: grid;
    color: var(--text-dim);
    transform: rotate(180deg);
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
