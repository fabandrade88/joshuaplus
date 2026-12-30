<script lang="ts">
  // Progress of the separation engine's download, which only starts when the
  // user agrees to its size (App Review Guideline 4.2.3).
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";

  const percent = $derived(Math.round((app.modelProgress ?? 0) * 100));
</script>

{#if app.modelProgress !== null}
  <section>
    <p class="tabular">{i18n.t("phone.engineGetting", { p: percent })}</p>
    <div role="progressbar" aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100" aria-label={i18n.t("phone.engineTitle")}>
      <span style={`width:${percent}%`}></span>
    </div>
  </section>
{/if}

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
  }
  p {
    margin: 0;
  }
  div {
    height: 4px;
    background: var(--line-strong);
  }
  span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
</style>
