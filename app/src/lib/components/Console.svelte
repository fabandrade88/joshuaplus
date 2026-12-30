<script lang="ts">
  // The mixing desk. The song's stems form one group that can be collapsed
  // into a single "Song" strip, leaving room for recording channels later.
  import { app } from "../app.svelte";
  import { i18n } from "../i18n/index.svelte";
  import { keptTakes } from "../keptTakes.svelte";
  import { STEM_COLORS, stemLabelKey } from "../stems";
  import ChannelStrip from "./ChannelStrip.svelte";
  import ClickPedal from "./ClickPedal.svelte";
  import MeterStrip from "./MeterStrip.svelte";
  import MidiStrip from "./MidiStrip.svelte";
  import Icon from "./Icon.svelte";

  const project = $derived(app.song?.project);
  const takes = $derived(project?.takes ?? []);
  const anySolo = $derived((project?.tracks.some((t) => t.solo) ?? false) || takes.some((t) => t.solo));
  const masterLevel = $derived(Math.max(app.masterMeter[0], app.masterMeter[1]));

  // Inputs and takes need the room: when a song opens with them, or they
  // appear (first take, an interface plugged in), the song's tracks fold into
  // one strip so nothing hides off screen. Expanding them is the user's call.
  const hasExtra = $derived(app.liveInputs.length > 0 || !!app.drums?.connected || takes.length > 0);
  // The song with other takes, or another song.
  $effect(() => {
    void app.song;
    void keptTakes.refresh();
  });

  let seen = "";
  $effect(() => {
    const key = `${project?.id ?? ""}:${hasExtra}`;
    if (key !== seen && hasExtra) app.songCollapsed = true;
    seen = key;
  });
</script>

{#if project}
  <section class="console">
    <div class="scroller">
      <div class="group" class:collapsed={app.songCollapsed}>
        <header>
          <span class="group-name">{i18n.t("console.song")}</span>
          <button class="toggle" title={`${i18n.t("mix.reset")} — ${i18n.t("mix.resetHint")}`} aria-label={i18n.t("mix.reset")} onclick={() => app.resetMix()}>
            <Icon name="reset" size={13} />
            {#if !app.songCollapsed}<span class="toggle-text">{i18n.t("mix.reset")}</span>{/if}
          </button>
          <button
            class="toggle"
            title={app.songCollapsed ? i18n.t("console.expand") : i18n.t("console.collapse")}
            onclick={() => app.toggleSongCollapsed()}
          >
            <Icon name={app.songCollapsed ? "plus" : "back"} size={13} />
            <span class="toggle-text">{app.songCollapsed ? i18n.t("console.expand") : i18n.t("console.collapse")}</span>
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
          {#if !app.songCollapsed}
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
                  caption={i18n.t("gear.directMonitorVolume")}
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
            <span class="group-name">{i18n.t("record.takes")}</span>
            <button class="toggle" title={i18n.t("record.keptOpen")} onclick={() => (keptTakes.open = true)}>
              <Icon name="mic" size={13} />
              <span class="toggle-text tabular">{i18n.t("record.keptShort", { n: keptTakes.recordings, max: keptTakes.most })}</span>
            </button>
            <button class="toggle" title={i18n.t("mix.balanceHint")} disabled={app.balancing} onclick={() => app.autoBalance()}>
              <Icon name="spark" size={13} />
              <span class="toggle-text">{app.balancing ? i18n.t("mix.balancing") : i18n.t("mix.balanceShort")}</span>
            </button>
          </header>
          <div class="strips">
            {#each takes as take, j (take.id)}
              <ChannelStrip
                kind="take"
                name={take.name}
                color="var(--danger)"
                gainDb={take.gainDb}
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
      <ClickPedal />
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
    min-height: 380px;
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
    justify-content: space-between;
    gap: 12px;
    padding: 0 4px;
  }
  .takes .group-name {
    color: var(--danger);
  }
  .group-name {
    font-size: var(--fs-label);
    font-weight: 500;
    color: var(--accent);
  }
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--fs-small);
    color: var(--text-faint);
    white-space: nowrap;
  }
  .toggle {
    min-width: 0;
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
  .divider {
    width: 1px;
    margin: 6px 2px;
    background: var(--line-strong);
  }
</style>
