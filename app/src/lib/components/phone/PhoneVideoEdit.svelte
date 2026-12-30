<script lang="ts">
  // What a video will look like: its shape, the texts on it and its part of
  // the song. The picture above is drawn by what will draw the video.
  import { app } from "../../app.svelte";
  import { formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { takeVideo } from "../../takeVideo.svelte";
  import type { OpenFilm, VideoChoices } from "../../types";
  import { FORMATS } from "../../video/formats";
  import { lengthOf } from "../../videoCut";
  import { videoEditor } from "../../videoEditor.svelte";
  import Icon from "../Icon.svelte";
  import VideoCut from "./VideoCut.svelte";
  import VideoProgress from "./VideoProgress.svelte";

  /** Longest line of the user's own (`MAX_LINE_CHARS` in the backend). */
  const MAX_LINE = 80;

  let { film }: { film: OpenFilm } = $props();

  const project = $derived(app.song?.project);
  const choices = $derived(videoEditor.choices);
  const formats = $derived([{ id: "filmed", width: film.width, height: film.height } as const, ...FORMATS]);
  const written = $derived<{ id: "cover" | "title" | "artist"; there: boolean }[]>([
    { id: "cover", there: !!app.song?.cover },
    { id: "title", there: !!project?.title },
    { id: "artist", there: !!project?.metadata?.artist },
  ]);
  const cutAtStart = $derived(videoEditor.part.from > film.part.from);

  const box = (width: number, height: number) => {
    const scale = 22 / Math.max(width, height);
    return `width:${width * scale}px;height:${height * scale}px`;
  };
  const text = (e: Event) => videoEditor.set({ line: (e.currentTarget as HTMLInputElement).value });
  const format = (id: VideoChoices["format"]) => videoEditor.set({ format: id });
</script>

<header>
  <button data-back class="icon" aria-label={i18n.t("phone.back")} onclick={() => videoEditor.close()}><Icon name="back" size={24} /></button>
  <h1>{i18n.t("phone.edit.heading")}</h1>
</header>

<div class="body">
  <div class="picture">
    {#if videoEditor.still}
      <img src={videoEditor.still} alt={i18n.t("phone.edit.picture")} />
    {:else}
      <p role="status">{i18n.t(videoEditor.stillFailed ? "phone.edit.noPicture" : "phone.edit.loading")}</p>
    {/if}
  </div>

  <div class="scroll" inert={takeVideo.making !== null}>
    <h2 id="format">{i18n.t("phone.edit.format")}</h2>
    <div class="formats" role="radiogroup" aria-labelledby="format">
      {#each formats as f (f.id)}
        <button role="radio" aria-checked={choices.format === f.id} onclick={() => format(f.id)}>
          <span class="shape"><span style={box(f.width, f.height)}></span></span>
          <span>{i18n.t(`phone.edit.format.${f.id}`)}</span>
        </button>
      {/each}
    </div>
    {#if videoEditor.cropped}
      {@const sides = videoEditor.cropped === "sides"}
      <label class="focus">
        <span>{i18n.t("phone.edit.keep")}</span>
        <span class="slider">
          <span class="sub">{i18n.t(sides ? "phone.edit.left" : "phone.edit.top")}</span>
          <input type="range" min="0" max="1" step="0.01" value={videoEditor.focus} oninput={(e) => videoEditor.setFocus(e.currentTarget.valueAsNumber)} />
          <span class="sub">{i18n.t(sides ? "phone.edit.right" : "phone.edit.bottom")}</span>
        </span>
      </label>
    {/if}

    <h2>{i18n.t("phone.edit.texts")}</h2>
    {#each written.filter((w) => w.there) as w (w.id)}
      <label class="line">
        <span>{i18n.t(`phone.edit.${w.id}`)}</span>
        <input type="checkbox" checked={choices[w.id]} onchange={(e) => videoEditor.set({ [w.id]: e.currentTarget.checked })} />
      </label>
    {/each}
    <label class="own">
      <span>{i18n.t("phone.edit.line")}</span>
      <input type="text" dir="auto" maxlength={MAX_LINE} autocomplete="off" enterkeyhint="done" placeholder={i18n.t("phone.edit.linePlaceholder")} value={choices.line} oninput={text} onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
    </label>

    <h2>{i18n.t("phone.edit.cut")}</h2>
    <VideoCut {film} />
    {#if videoEditor.bars.length > 0}
      <label class="line">
        <span>{i18n.t("phone.edit.snap")}</span>
        <input type="checkbox" bind:checked={videoEditor.snapping} />
      </label>
    {/if}
    <p class="hint">{i18n.t("phone.edit.cutHint")}</p>
    {#if !videoEditor.drawn}
      <p class="hint">{i18n.t(cutAtStart ? "phone.edit.copiedCut" : "phone.edit.copied")}</p>
    {/if}
  </div>
</div>

<footer>
  {#if takeVideo.making}
    <VideoProgress />
  {:else if videoEditor.upToDate}
    <p class="sub">{i18n.t(app.info?.privateLibrary ? "phone.video.temporary" : "phone.video.ready")}</p>
    <div class="buttons">
      <button class="plain" onclick={() => takeVideo.watch()}>{i18n.t("phone.video.watch")}</button>
      <button class="action" onclick={() => takeVideo.share()}>{i18n.t("phone.export.share")}</button>
    </div>
  {:else}
    <button class="action" disabled={!app.canPlay || app.exportProgress !== null} onclick={() => videoEditor.make()}>
      {i18n.t("phone.video.make")} · <span class="tabular">{formatTime(lengthOf(videoEditor.part))}</span>
    </button>
  {/if}
</footer>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px 16px 8px 4px;
    border-bottom: 1px solid var(--line);
  }
  h1 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 600;
  }
  h2 {
    margin: 20px 0 8px;
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  /* It stays in sight while the choices below it change. */
  .picture {
    flex: none;
    display: grid;
    place-items: center;
    height: 36vh;
    padding: 12px 16px;
    border-bottom: 1px solid var(--line);
    background: var(--bg-raised);
  }
  img {
    max-width: 100%;
    max-height: 100%;
    min-height: 0;
    object-fit: contain;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 16px 16px;
  }
  .scroll[inert] {
    opacity: 0.4;
  }
  p {
    margin: 12px 0;
    line-height: 1.5;
  }
  .hint,
  .sub {
    color: var(--text-dim);
  }
  .sub {
    font-size: var(--fs-small);
  }
  .formats {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(132px, 1fr));
    gap: 8px;
  }
  .formats button {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 52px;
    padding: 6px 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    text-align: left;
    line-height: 1.3;
  }
  .formats [aria-checked="true"] {
    border-color: var(--accent);
    color: var(--accent-strong);
  }
  .shape {
    flex: none;
    display: grid;
    place-items: center;
    width: 24px;
  }
  .shape span {
    border: 2px solid currentColor;
  }
  .focus {
    display: grid;
    gap: 4px;
    margin-top: 14px;
  }
  .slider {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .slider input {
    flex: 1;
    min-width: 0;
    height: 44px;
    accent-color: var(--accent);
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 48px;
    border-bottom: 1px solid var(--line);
  }
  .line input {
    width: 24px;
    height: 24px;
    accent-color: var(--accent);
  }
  .own {
    display: grid;
    gap: 6px;
    margin-top: 12px;
  }
  .own input {
    min-height: 48px;
    width: 100%;
    padding: 8px 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
    /* iOS zooms into smaller ones. */
    font-size: 16px;
  }
  footer {
    padding: 12px 16px calc(12px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--line-strong);
    background: var(--bg-raised);
  }
  footer p {
    margin: 0 0 10px;
  }
  .buttons {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  footer button {
    width: 100%;
    min-height: 52px;
    padding: 8px 12px;
    border-radius: var(--radius);
    font-weight: 600;
  }
  .plain {
    border: 1px solid var(--line-strong);
  }
  .action {
    background: var(--accent);
    color: var(--accent-ink);
  }
  .action:disabled {
    opacity: 0.4;
  }
  @media (orientation: landscape) and (max-height: 520px) {
    .body {
      flex-direction: row;
    }
    .picture {
      width: 42%;
      height: auto;
      border-right: 1px solid var(--line);
      border-bottom: 0;
    }
    .scroll {
      width: 0;
    }
  }
</style>
