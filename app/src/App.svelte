<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "./lib/app.svelte";
  import { desk } from "./lib/desk.svelte";
  import { i18n } from "./lib/i18n/index.svelte";
  import { controlTakes } from "./lib/songKeys";
  import { songScreen } from "./lib/songScreen.svelte";
  import AboutView from "./lib/components/AboutView.svelte";
  import FolderView from "./lib/components/FolderView.svelte";
  import GearView from "./lib/components/GearView.svelte";
  import HelpView from "./lib/components/HelpView.svelte";
  import Home from "./lib/components/Home.svelte";
  import SettingsView from "./lib/components/SettingsView.svelte";
  import ExportDialog from "./lib/components/ExportDialog.svelte";
  import TakesDialog from "./lib/components/TakesDialog.svelte";
  import ExportsView from "./lib/components/ExportsView.svelte";
  import VideoStudio from "./lib/components/VideoStudio.svelte";
  import Sidebar from "./lib/components/Sidebar.svelte";
  import BarMap from "./lib/components/BarMap.svelte";
  import GuideWindow from "./lib/components/GuideWindow.svelte";
  import Console from "./lib/components/Console.svelte";
  import SongDeck from "./lib/components/SongDeck.svelte";
  import Welcome from "./lib/components/Welcome.svelte";
  import PhoneApp from "./lib/components/phone/PhoneApp.svelte";

  onMount(() => {
    void app.init();
    // Block the webview's default navigation on dropped files.
    const prevent = (e: DragEvent) => e.preventDefault();
    window.addEventListener("dragover", prevent);
    window.addEventListener("drop", prevent);
    return () => {
      window.removeEventListener("dragover", prevent);
      window.removeEventListener("drop", prevent);
    };
  });

  $effect(() => {
    document.documentElement.lang = i18n.locale;
  });

  /** The song screen on a computer shows messages over its bar map, unless
   *  the video studio covers it. */
  const onDesk = $derived(!app.phone && app.view.kind === "song" && !!app.song && !app.videoOpen);

  /** The focus came from the keyboard and not from a click. */
  let byKeyboard = false;

  function onKey(e: KeyboardEvent): void {
    if (e.key === "Tab") byKeyboard = true;
    if (app.view.kind !== "song" || controlTakes(e.target as Element | null, e.code, byKeyboard)) return;
    if (e.code === "Space") {
      e.preventDefault();
      void app.togglePlay();
    } else if (e.code === "Home" || e.code === "Enter") {
      e.preventDefault();
      void app.seek(app.loop && app.loopEnabled ? app.loop.start : 0);
    } else if (e.code === "KeyL") {
      void app.toggleLoop();
    }
  }
</script>

<svelte:window bind:innerWidth={desk.width} onkeydown={onKey} onpointerdowncapture={() => (byKeyboard = false)} />

<div class="shell">
  {#if !app.ready}
    <div class="splash"></div>
  {:else if app.phone}
    <PhoneApp />
  {:else if !app.hasWorkspace}
    <Welcome />
  {:else}
    <Sidebar />
    <main>
      {#if app.view.kind === "song" && app.song}
        <SongDeck />
        <BarMap />
        <Console />
      {:else if app.view.kind === "about"}
        <AboutView />
      {:else if app.view.kind === "help"}
        <HelpView />
      {:else if app.view.kind === "exports"}
        <ExportsView />
      {:else if app.view.kind === "gear"}
        <GearView />
      {:else if app.view.kind === "settings"}
        <SettingsView />
      {:else if app.view.kind === "folder"}
        <FolderView folderKey={app.view.folder} />
      {:else}
        <Home />
      {/if}
    </main>
  {/if}

  {#if app.toast && !songScreen.showing && !onDesk}
    <div class="toast" class:phone={app.phone} role="status">{app.toast}</div>
  {/if}
</div>

{#if !app.phone}
  <ExportDialog />
  <TakesDialog />
  {#if app.view.kind === "song" && app.song && (app.chordsOn || app.lyricsOn)}<GuideWindow />{/if}
  {#if app.videoOpen}<VideoStudio />{/if}
{/if}

<style>
  .shell {
    display: flex;
    height: 100%;
  }
  .splash {
    flex: 1;
    background: var(--bg);
  }
  main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    /* The song view needs ~600 px; on shorter windows scroll rather than clip. */
    overflow-y: auto;
    overflow-x: hidden;
    background: var(--bg);
  }
  .toast {
    position: fixed;
    left: 50%;
    bottom: 24px;
    translate: -50% 0;
    max-width: min(560px, calc(100vw - 32px));
    padding: 10px 16px;
    border-radius: var(--radius);
    background: var(--bg-active);
    border: 1px solid var(--line-strong);
    font-weight: 600;
    z-index: 60; /* above the video studio */
    animation: rise 0.2s ease-out;
  }
  .toast.phone {
    z-index: auto;
    /* Clear of the transport at the bottom. */
    bottom: auto;
    top: calc(env(safe-area-inset-top) + 12px);
    width: calc(100vw - 32px);
  }
  @keyframes rise {
    from {
      opacity: 0;
      translate: -50% 8px;
    }
  }
</style>
