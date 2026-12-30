<script lang="ts">
  // The song as a whole: all its instruments together or, without separation,
  // its only track.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import PhoneChannel from "./PhoneChannel.svelte";

  const project = $derived(app.song?.project);
  const separated = $derived(!!project && app.isSeparated(project));
  const whole = $derived(separated ? undefined : project?.tracks[0]);
</script>

{#if project}
  <PhoneChannel
    kind="song"
    name={i18n.t("phone.mix.song")}
    color="var(--text)"
    gainDb={whole ? whole.gainDb : (project.songGainDb ?? 0)}
    muted={whole ? whole.muted : (project.songMuted ?? false)}
    onchange={(patch) => void (whole ? app.updateTrack(0, patch) : app.updateSongBus(patch.gainDb ?? null, patch.muted ?? null))}
  />
{/if}
