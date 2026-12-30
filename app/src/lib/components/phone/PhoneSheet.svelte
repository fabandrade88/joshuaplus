<script lang="ts">
  // A panel that comes up from the bottom of the screen. The page behind it
  // rests until it is closed.
  import { onMount, type Snippet } from "svelte";
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import Icon from "../Icon.svelte";

  let {
    title,
    onclose,
    tall = false,
    player = false,
    children,
  }: { title: string; onclose: () => void; tall?: boolean; player?: boolean; children: Snippet } = $props();

  const playing = $derived(app.transport.playing || app.transport.countingIn);

  const id = $props.id();
  let dialog = $state<HTMLDialogElement>();
  onMount(() => {
    const before = document.activeElement;
    dialog?.showModal();
    // A panel that is taken away instead of closed leaves the focus nowhere.
    return () => before instanceof HTMLElement && before.isConnected && before.focus({ preventScroll: true });
  });
</script>

<!-- A tap beside the panel lands on the dialog itself. The keyboard has Escape. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} class:tall aria-labelledby={id} {onclose} onclick={(e) => e.target === dialog && dialog?.close()}>
  <div class="panel">
    <header>
      <h2 {id}>{title}</h2>
      {#if player}
        <!-- The song's own button is behind the panel. -->
        <button class="play" aria-label={i18n.t(playing ? "transport.pause" : "transport.play")} disabled={!app.canPlay || app.songHeld} onclick={() => app.togglePlay()}>
          <Icon name={playing ? "pause" : "play"} size={20} fill />
        </button>
      {/if}
      <button data-back class="icon" aria-label={i18n.t("common.close")} onclick={() => dialog?.close()}><Icon name="close" size={22} /></button>
    </header>
    {@render children()}
    {#if app.toast}<p class="toast" role="alert">{app.toast}</p>{/if}
  </div>
</dialog>

<style>
  dialog {
    width: 100%;
    max-width: 640px;
    max-height: 85%;
    margin: auto auto 0;
    padding: 0;
    border: 1px solid var(--line-strong);
    border-width: 1px 0 0;
    background: var(--bg-raised);
    color: var(--text);
    overflow: hidden;
  }
  dialog[open] {
    display: flex;
  }
  dialog.tall {
    height: calc(100% - env(safe-area-inset-top) - 8px);
    max-height: none;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 60%);
  }
  .panel {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 0 0 env(safe-area-inset-bottom);
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 8px 4px 16px;
  }
  h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    color: var(--text-dim);
  }
  .play {
    display: grid;
    place-items: center;
    flex: none;
    width: 56px;
    height: 44px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--accent-ink);
  }
  .play:disabled {
    opacity: 0.4;
  }
  .toast {
    margin: 0;
    padding: 12px 16px;
    border-top: 1px solid var(--accent);
    line-height: 1.5;
  }
</style>
