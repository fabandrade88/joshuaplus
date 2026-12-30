<script lang="ts">
  // What makes the song sound or run differently right now, whichever part of
  // the screen turned it on. A tap turns it off. What silences something comes
  // first: it must not be behind the edge.
  import { app } from "../../app.svelte";
  import { formatTime } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { hearOnly } from "../../phoneMix";
  import { practice } from "../../practice.svelte";
  import { stemLabelKey } from "../../stems";
  import { takeVideo } from "../../takeVideo.svelte";
  import Icon from "../Icon.svelte";

  let { onexport }: { onexport: () => void } = $props();

  const project = $derived(app.song?.project);
  const alone = $derived((project?.tracks ?? []).flatMap((t, i) => (t.solo ? [{ i, name: i18n.t(stemLabelKey(t.stem)) }] : [])));
  /** Without separation the only track is the song. */
  const whole = $derived(project && !app.isSeparated(project) ? project.tracks[0] : undefined);
  const silent = $derived(whole ? whole.muted : (project?.songMuted ?? false));
  const exporting = $derived(app.exportProgress !== null && !takeVideo.making);

  const all = $derived([
    ...(silent
      ? [{ text: i18n.t("phone.active.songMuted"), off: () => void (whole ? app.updateTrack(0, { muted: false }) : app.updateSongBus(null, false)) }]
      : []),
    ...(alone.length > 0
      ? [
          {
            text: i18n.t("phone.active.only", { names: alone.map((t) => t.name).join(", ") }),
            off: () => alone.forEach((t) => hearOnly(t.i, false)),
          },
        ]
      : []),
    ...(practice.on ? [{ text: practice.text, off: () => practice.reset() }] : []),
    ...(app.loop && app.loopEnabled
      ? [{ text: `${i18n.t("phone.loop.running")} ${formatTime(app.loop.start)} – ${formatTime(app.loop.end)}`, off: () => void app.toggleLoop() }]
      : []),
  ]);
</script>

{#if all.length > 0 || exporting}
  <div class="active" role="group" aria-label={i18n.t("phone.active.title")}>
    {#if exporting}
      <button class="tabular" onclick={onexport}>{i18n.t("export.running")} · {Math.round((app.exportProgress ?? 0) * 100)}%</button>
    {/if}
    {#each all as one (one.text)}
      <button aria-label={i18n.t("phone.active.off", { what: one.text })} disabled={app.songHeld} onclick={one.off}>
        <span class="tabular">{one.text}</span><Icon name="close" size={16} />
      </button>
    {/each}
  </div>
{/if}

<style>
  .active {
    display: flex;
    gap: 8px;
    padding: 6px 16px;
    overflow-x: auto;
    border-top: 1px solid var(--line);
    scrollbar-width: none;
  }
  .active::-webkit-scrollbar {
    display: none;
  }
  button {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    min-height: 44px;
    max-width: 100%;
    padding: 0 12px;
    border: 1px solid var(--accent);
    border-radius: var(--radius);
    color: var(--accent);
    font-size: var(--fs-small);
    white-space: nowrap;
  }
  span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
