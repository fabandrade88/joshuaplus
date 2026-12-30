<script lang="ts">
  // The phone app's screens. They share the store and the backend with the
  // desktop app; only the layout is different.
  import { onMount } from "svelte";
  import { app } from "../../app.svelte";
  import { catalog } from "../../catalog.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { keepScreenOn, watchScreen } from "../../screenLock";
  import PhoneAbout from "./PhoneAbout.svelte";
  import PhoneLibrary from "./PhoneLibrary.svelte";
  import PhoneSong from "./PhoneSong.svelte";

  onMount(() => {
    document.documentElement.classList.add("phone");
    void takes.init();
    document.addEventListener("visibilitychange", takeSoundBack);
    const unwatch = watchScreen();
    return () => {
      document.removeEventListener("visibilitychange", takeSoundBack);
      unwatch();
    };
  });

  /** A song opened during a call has no sound output: open it again after. */
  function takeSoundBack(): void {
    if (document.visibilityState !== "visible" || app.canPlay || app.songHeld || app.loadingId !== null) return;
    void app.reopenSong(false);
  }

  $effect(() => {
    keepScreenOn(
      app.importing ||
        catalog.busy ||
        app.modelProgress !== null ||
        app.exportProgress !== null ||
        app.transport.playing ||
        app.transport.countingIn ||
        app.songHeld,
    );
  });
</script>

<main>
  {#if app.view.kind === "song" && app.song}
    <PhoneSong />
  {:else if app.view.kind === "about"}
    <PhoneAbout />
  {:else}
    <PhoneLibrary />
  {/if}
</main>

<style>
  main {
    flex: 1;
    min-width: 0;
    max-width: 640px; /* a tablet shows the same column, centred */
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    padding: env(safe-area-inset-top) env(safe-area-inset-right) 0 env(safe-area-inset-left);
  }
</style>
