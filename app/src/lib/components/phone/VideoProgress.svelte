<script lang="ts">
  // How far the video is that is being made, and the way out.
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import { takeVideo } from "../../takeVideo.svelte";

  const percent = $derived(Math.round((app.exportProgress ?? 0) * 100));
</script>

<div class="row">
  <p class="tabular">{i18n.t("phone.video.making")} · {percent}%</p>
  <button onclick={() => takeVideo.cancel()}>{i18n.t("common.cancel")}</button>
</div>
<div class="bar" role="progressbar" aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100" aria-label={i18n.t("phone.video.making")}>
  <span style={`width:${percent}%`}></span>
</div>
<p class="sub">{i18n.t("phone.keepOpen")}</p>

<style>
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  button {
    flex: none;
    min-height: 44px;
    padding: 4px 16px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }
  .bar {
    height: 6px;
    margin: 10px 0;
    background: var(--line-strong);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .sub {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
</style>
