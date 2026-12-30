<script lang="ts">
  // The chord and the line being sung, right above the buttons: readable from
  // the instrument while the rest of the screen scrolls.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { practice, transposed } from "../../practice.svelte";
  import { chordAt, lineAt } from "../../timeline";

  /** Lines show a little early, so that the singer can read ahead. */
  const LEAD_SECS = 0.3;

  const at = $derived(app.transport.positionSecs);
  /** In the key that is heard. */
  const chart = $derived(app.chords && transposed(app.chords, practice.key));
  const chords = $derived(app.chordsOn ? (chart?.chords ?? []) : []);
  const now = $derived(chordAt(chords, at));
  const coming = $derived.by(() => {
    const next = now >= 0 ? now + 1 : chords.findIndex((c) => c.start > at);
    return next >= 0 ? chords.slice(next, next + 3) : [];
  });
  const lines = $derived(app.lyricsOn ? (app.lyrics?.synced ?? []) : []);
  const line = $derived(lineAt(lines, at + LEAD_SECS, app.lyrics?.offsetSecs ?? 0));
</script>

{#if app.chordsOn || lines.length > 0}
  <div class="guide">
    {#if app.chordsOn}
      {#if app.chordsStatus === "loading"}
        <p role="status">{i18n.t("guide.chordsLoading")}</p>
      {:else if app.chordsStatus === "failed"}
        <p role="status">{i18n.t("guide.chordsFailed")}</p>
      {:else}
        <div class="chords">
          <strong>{chords[now]?.name ?? "–"}</strong>
          {#each coming as chord (chord.start)}<span>{chord.name}</span>{/each}
          {#if chart}<span class="key">{i18n.t("guide.key", { key: chart.key })}</span>{/if}
        </div>
      {/if}
    {/if}
    {#if lines.length > 0}
      <p class="line">{lines[line]?.text || "…"}</p>
      <p>{lines[line + 1]?.text ?? ""}</p>
    {/if}
  </div>
{/if}

<style>
  .guide {
    display: grid;
    gap: 4px;
    padding: 10px 16px;
    border-top: 1px solid var(--line-strong);
    background: var(--bg-panel);
  }
  .chords {
    display: flex;
    align-items: baseline;
    gap: 16px;
    color: var(--text-dim);
    font-size: var(--fs-title);
  }
  strong {
    min-width: 2.2ch;
    color: var(--accent);
    font-size: 30px;
    line-height: 1.1;
  }
  .key {
    margin-left: auto;
    font-size: var(--fs-small);
  }
  p {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-dim);
  }
  .line {
    color: var(--text);
    font-weight: 600;
  }
</style>
