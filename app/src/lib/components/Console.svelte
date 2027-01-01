<script lang="ts">
  import { tick } from "svelte";
  // The mixing desk. The song's stems form one group that can be collapsed
  // into a single "Song" strip, leaving room for inputs and recordings.
  import { app } from "../app.svelte";
  import { desk } from "../desk.svelte";
  import { MAX_TAKE_DB } from "../format";
  import { i18n } from "../i18n/index.svelte";
  import { keptTakes } from "../keptTakes.svelte";
  import { STEM_COLORS, stemLabelKey } from "../stems";
  import ChannelStrip from "./ChannelStrip.svelte";
  import ClickStrip from "./ClickStrip.svelte";
  import MeterStrip from "./MeterStrip.svelte";
  import MidiStrip from "./MidiStrip.svelte";
  import Icon from "./Icon.svelte";
  import TempoPanel from "./TempoPanel.svelte";

  const project = $derived(app.song?.project);
  const takes = $derived(project?.takes ?? []);
  const anySolo = $derived((project?.tracks.some((t) => t.solo) ?? false) || takes.some((t) => t.solo));
  const masterLevel = $derived(Math.max(app.masterMeter[0], app.masterMeter[1]));

  /** What the folded strip would hide: instruments muted or on solo. */
  const instruments = (on: "muted" | "solo"): string =>
    (project?.tracks ?? []).filter((t) => t[on]).map((t) => i18n.t(stemLabelKey(t.stem))).join(", ");
  const mutedNames = $derived(instruments("muted"));
  const soloNames = $derived(instruments("solo"));
  const hidden = $derived(
    [mutedNames && i18n.t("console.muted", { list: mutedNames }), soloNames && i18n.t("console.soloed", { list: soloNames })].filter(Boolean),
  );

  // Inputs and takes need room too: when not all of it fits, the song's
  // tracks fold into one strip, and unfold when it fits again. Measured when
  // something appears or goes (a take, an interface) and when the room
  // changes (window, menu, tempo controls). Once the user folds or unfolds
  // them here, that choice is kept.
  const hasExtra = $derived(app.liveInputs.length > 0 || !!app.drums?.connected || takes.length > 0);
  const fits = $derived([project?.id, app.liveInputs.length, !!app.drums?.connected, takes.length, desk.width, desk.menuOpen, desk.tempoOpen].join());
  // The song with other takes, or another song.
  $effect(() => {
    void app.song;
    void keptTakes.refresh();
  });

  let scroller: HTMLDivElement | undefined = $state();
  let songGroup: HTMLDivElement | undefined = $state();
  /** The button that was pressed goes away: its counterpart gets the focus. */
  async function fold(): Promise<void> {
    app.toggleSongCollapsed();
    await tick();
    songGroup?.querySelector<HTMLElement>(".fold")?.focus();
  }
  let seen = "";
  $effect(() => {
    if (fits === seen) return;
    seen = fits;
    if (app.songFoldChosen) return;
    app.songCollapsed = false;
    if (hasExtra) void tick().then(() => (app.songCollapsed = !!scroller && scroller.scrollWidth > scroller.clientWidth + 1));
  });
</script>

{#if project}
  <section class="console">
    <div class="scroller" bind:this={scroller}>
      <div class="group" class:collapsed={app.songCollapsed} bind:this={songGroup}>
        <header>
          <span class="group-name">{i18n.t("console.song")}</span>
          {#if !app.songCollapsed}
            <button class="toggle fold" onclick={fold}>
              <Icon name="back" size={13} />
              <span class="toggle-text">{i18n.t("console.collapse")}</span>
            </button>
          {/if}
          <button class="toggle last" title={`${i18n.t("mix.reset")} — ${i18n.t("mix.resetHint")}`} aria-label={i18n.t("mix.reset")} onclick={() => app.resetMix()}>
            <Icon name="reset" size={13} />
            {#if !app.songCollapsed}<span class="toggle-text">{i18n.t("mix.reset")}</span>{/if}
          </button>
        </header>
        <div class="strips">
          <ChannelStrip
            kind="song"
            name={i18n.t("console.song")}
            color="var(--accent)"
            wide
            gainDb={project.songGainDb ?? 0}
            muted={project.songMuted ?? false}
            level={app.songMeter}
            onchange={(p) => app.updateSongBus(p.gainDb ?? null, p.muted ?? null)}
          />
          {#if app.songCollapsed}
            <button class="unfold fold" title={hidden.join(" · ") || undefined} aria-label={[i18n.t("console.expand"), ...hidden].join(". ")} onclick={fold}>
              <Icon name="plus" size={14} />
              <span class="upright">{i18n.t("console.expand")}</span>
              {#if mutedNames}<b class="muted">M</b>{/if}
              {#if soloNames}<b class="solo">S</b>{/if}
            </button>
          {:else}
            <div class="divider"></div>
            {#each project.tracks as track, i (track.stem)}
              <ChannelStrip
                kind={track.stem}
                name={i18n.t(stemLabelKey(track.stem))}
                color={STEM_COLORS[track.stem]}
                gainDb={track.gainDb}
                muted={track.muted}
                solo={track.solo}
                pan={track.pan}
                silenced={anySolo && !track.solo}
                level={app.meters[i] ?? 0}
                onchange={(patch) => app.updateTrack(i, patch)}
              />
            {/each}
          {/if}
        </div>
      </div>

      {#if app.liveInputs.length > 0 || app.drums?.connected}
        <div class="group">
          <header>
            <span class="group-name">{i18n.t("gear.inputs")}</span>
            <button class="toggle" title={i18n.t("gear.title")} aria-label={i18n.t("gear.title")} onclick={() => app.openGear()}><Icon name="plug" size={13} /></button>
          </header>
          <div class="strips">
            {#each app.liveInputs as input (input.index)}
              {#if input.directMonitor}
                <MeterStrip
                  kind="other"
                  name={input.name}
                  color="var(--ok)"
                  tag={i18n.t("console.direct")}
                  level={app.inputLevels[input.index] ?? 0}
                  caption={i18n.t("gear.hearMe")}
                  captionTitle={i18n.t("gear.hearMeHint")}
                  aboveDb={Math.max(0, input.gainDb)}
                  onabove={(gainDb) => app.updateInput(input.index, { gainDb })}
                  note={i18n.t("gear.directMonitor")}
                  noteTitle={i18n.t("gear.directMonitorHint")}
                  onnote={() => app.openGear()}
                  armed={input.canRecord ? input.armed : undefined}
                  armTitle={i18n.t("record.arm")}
                  onarm={() => app.toggleArm(input.index)}
                />
              {:else}
              <ChannelStrip
                kind="other"
                name={input.name}
                color="var(--ok)"
                gainDb={input.gainDb}
                maxDb={MAX_TAKE_DB}
                muted={!input.monitor || !input.monitorOk}
                level={app.inputLevels[input.index] ?? 0}
                armed={input.canRecord ? input.armed : undefined}
                onarm={() => app.toggleArm(input.index)}
                onchange={(p) => {
                  if (p.gainDb !== undefined) void app.updateInput(input.index, { gainDb: p.gainDb });
                  if (p.muted !== undefined && input.monitorOk) void app.updateInput(input.index, { monitor: !p.muted });
                }}
              />
              {/if}
            {/each}
            {#if app.drums?.connected}<MidiStrip />{/if}
          </div>
        </div>
      {/if}

      {#if takes.length > 0}
        <div class="group takes">
          <header>
            <button
              class="toggle all"
              title={`${i18n.t("record.keptOpen")} · ${i18n.t("record.keptShort", { n: keptTakes.recordings, max: keptTakes.most })}`}
              onclick={() => (keptTakes.open = true)}
            >
              <span class="tabular">{i18n.t("record.takes")} ({keptTakes.recordings})</span>
            </button>
            <button
              class="toggle last"
              class:busy={app.balancing}
              title={`${i18n.t("mix.level")} — ${i18n.t("mix.levelHint")}`}
              aria-label={i18n.t("mix.level")}
              disabled={app.balancing}
              onclick={() => app.levelTakes()}
            >
              <Icon name="level" size={15} />
            </button>
            <button
              class="toggle"
              class:busy={app.balancing}
              title={`${i18n.t("mix.balance")} — ${i18n.t("mix.balanceHint")}`}
              aria-label={i18n.t("mix.balance")}
              disabled={app.balancing}
              onclick={() => app.autoBalance()}
            >
              <Icon name="spark" size={15} />
              {#if takes.length > 2}<span class="toggle-text">{i18n.t("mix.balanceShort")}</span>{/if}
            </button>
          </header>
          <div class="strips">
            {#each takes as take, j (take.id)}
              <ChannelStrip
                kind="take"
                name={take.name}
                color="var(--danger)"
                gainDb={take.gainDb}
                maxDb={MAX_TAKE_DB}
                muted={take.muted}
                solo={take.solo}
                pan={take.pan}
                room={take.room ?? 0.3}
                tone={take.toneEq?.some((g) => g !== 0) ? (take.tone ?? 0) : 0}
                body={take.body ?? 0}
                silenced={anySolo && !take.solo}
                level={app.takeMeter(j)}
                ondelete={() => {
                  if (window.confirm(i18n.t("record.confirmDelete", { name: take.name }))) void app.deleteTake(take.id);
                }}
                onchange={(patch) => {
                  const { tone, ...rest } = patch;
                  if (tone !== undefined) void app.setTakeTone(take.id, tone);
                  if (Object.keys(rest).length > 0) void app.updateTake(take.id, rest);
                }}
              />
            {/each}
          </div>
        </div>
      {/if}
    </div>
    <!-- Metronome and master stay pinned; the channel groups scroll. -->
    <div class="pinned">
      {#if desk.tempoOpen}<TempoPanel />{/if}
      <ClickStrip />
      <ChannelStrip
        kind="master"
        name={i18n.t("console.master")}
        color="var(--text)"
        wide
        muteable={false}
        gainDb={project.masterGainDb}
        muted={false}
        level={masterLevel}
        onchange={(p) => p.gainDb !== undefined && app.setMasterGain(p.gainDb)}
      />
    </div>
  </section>
{/if}

<style>
  .console {
    flex: 1;
    min-height: 440px;
    display: flex;
    align-items: stretch;
    gap: 10px;
    padding: 12px 12px 14px;
    overflow: hidden;
    border-top: 1px solid var(--line);
    background: var(--bg);
  }
  .scroller {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: stretch;
    gap: 10px;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: thin;
    scrollbar-color: var(--line-strong) transparent;
  }
  .pinned {
    flex: none;
    display: flex;
    align-items: stretch;
    gap: 10px;
    padding-left: 10px;
    border-left: 1px solid var(--line);
  }
  .group {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px;
    border-radius: var(--radius-s);
    background: var(--bg-raised);
    border: 1px solid var(--line);
  }
  header {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 4px;
  }
  .toggle.all {
    color: var(--danger);
    font-size: var(--fs-label);
    font-weight: 500;
    text-decoration: underline dotted;
    text-underline-offset: 3px;
  }
  .toggle.last {
    margin-left: auto;
  }
  .toggle.busy {
    color: var(--accent);
  }
  .group-name {
    font-size: var(--fs-label);
    font-weight: 500;
    color: var(--accent);
  }
  .toggle {
    height: 24px;
    min-width: 24px;
    margin: -4px 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    font-size: var(--fs-small);
    color: var(--text-faint);
    white-space: nowrap;
  }
  .toggle-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .toggle:hover {
    color: var(--text);
  }
  .strips {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 5px;
  }
  /* The way back to the instruments, as tall as the strips. */
  .unfold {
    width: 34px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 12px 0 10px;
    border-radius: var(--radius-s);
    border: 1px dashed var(--line-strong);
    color: var(--text-dim);
  }
  .unfold:hover {
    color: var(--text);
    background: var(--bg-hover);
  }
  .upright {
    flex: 1;
    writing-mode: vertical-rl;
    font-size: var(--fs-small);
    text-align: left;
    white-space: nowrap;
  }
  .unfold b {
    width: 22px;
    height: 20px;
    border-radius: var(--radius-s);
    font-size: var(--fs-label);
    line-height: 20px;
    color: var(--accent-ink);
    background: var(--accent);
  }
  .unfold b.muted {
    background: var(--danger);
  }
  .divider {
    width: 1px;
    margin: 6px 2px;
    background: var(--line-strong);
  }
</style>
