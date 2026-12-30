<script lang="ts">
  // The instruments of the song and its metronome.
  import { confirm } from "@tauri-apps/plugin-dialog";
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { hearOnly, panExtra, silence } from "../../phoneMix";
  import { STEM_COLORS, stemLabelKey } from "../../stems";
  import Icon from "../Icon.svelte";
  import PhoneAmount from "./PhoneAmount.svelte";
  import PhoneChannel from "./PhoneChannel.svelte";
  import PhoneClick from "./PhoneClick.svelte";
  import PhoneOriginal from "./PhoneOriginal.svelte";
  import PhoneSheet from "./PhoneSheet.svelte";

  const project = $derived(app.song?.project);
  const separated = $derived(!!project && app.isSeparated(project));
  const anySolo = $derived(!!project?.tracks.some((t) => t.solo));
  /** Set beside a recording that is gone: without this nobody would find it. */
  const lowered = $derived(!project?.takes?.length && (project?.songGainDb ?? 0) !== 0);

  /** How many instruments are not in the middle. */
  const aside = $derived(project?.tracks.filter((t) => t.pan !== 0).length ?? 0);
  let placing = $state(false);

  async function resetMix(): Promise<void> {
    const sure = await confirm(i18n.t("mix.resetConfirm"), { okLabel: i18n.t("mix.reset"), cancelLabel: i18n.t("common.cancel") });
    if (sure) await app.resetMix(true);
  }
</script>

{#if project}
  <ul>
    {#if !separated || lowered}<PhoneOriginal />{/if}
    {#if separated}
      {#each project.tracks as t, i (t.file)}
        <PhoneChannel
          kind={t.stem}
          name={i18n.t(stemLabelKey(t.stem))}
          color={STEM_COLORS[t.stem]}
          gainDb={t.gainDb}
          muted={t.muted}
          silenced={(anySolo && !t.solo) || (project.songMuted ?? false)}
          solo={{ on: t.solo, toggle: () => hearOnly(i, !t.solo) }}
          onchange={(patch) => (patch.muted === undefined ? void app.updateTrack(i, patch) : silence(i, patch.muted))}
        />
      {/each}
    {/if}
    <PhoneClick />
    <PhoneChannel
      kind="master"
      name={i18n.t("phone.mix.master")}
      color="var(--text)"
      gainDb={project.masterGainDb}
      onchange={(patch) => patch.gainDb !== undefined && void app.setMasterGain(patch.gainDb)}
    />
  </ul>
  <div class="more">
    {#if separated}
      <button class:on={aside > 0} onclick={() => (placing = true)}>{i18n.t("phone.pan.title")}{aside > 0 ? ` · ${aside}` : ""}</button>
    {/if}
    <button onclick={resetMix}><Icon name="reset" size={18} />{i18n.t("mix.reset")}</button>
  </div>

  {#if placing}
    <PhoneSheet title={i18n.t("phone.pan.title")} player onclose={() => (placing = false)}>
      <div class="panel">
        <p>{i18n.t("phone.pan.hint")}</p>
        {#each project.tracks as t, i (t.file)}
          <PhoneAmount extra={panExtra(i18n.t(stemLabelKey(t.stem)), t.pan, (pan) => void app.updateTrack(i, { pan }))} />
        {/each}
      </div>
    </PhoneSheet>
  {/if}
{/if}

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .more {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 12px 0 4px;
  }
  .more button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    flex: 1 1 auto;
    min-height: 48px;
    padding: 6px 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    font-size: var(--fs-small);
  }
  .more .on {
    border-color: var(--accent);
    color: var(--accent);
  }
  .panel {
    display: grid;
    gap: 10px;
    padding: 0 16px 20px;
  }
  p {
    margin: 0;
    color: var(--text-dim);
    line-height: 1.5;
  }
</style>
