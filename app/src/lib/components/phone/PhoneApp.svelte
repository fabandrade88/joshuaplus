<script lang="ts">
  // The phone app's screens. They share the store and the backend with the
  // desktop app; only the layout is different.
  import { onMount } from "svelte";
  import { api } from "../../api";
  import { app } from "../../app.svelte";
  import { camera } from "../../camera.svelte";
  import { catalog } from "../../catalog.svelte";
  import { microphone } from "../../microphone.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { keepScreenOn, watchScreen } from "../../screenLock";
  import { videoEditor } from "../../videoEditor.svelte";
  import PhoneAbout from "./PhoneAbout.svelte";
  import PhoneCamera from "./PhoneCamera.svelte";
  import PhoneInput from "./PhoneInput.svelte";
  import PhoneLibrary from "./PhoneLibrary.svelte";
  import PhoneSong from "./PhoneSong.svelte";
  import PhoneVideoEdit from "./PhoneVideoEdit.svelte";

  onMount(() => {
    document.documentElement.classList.add("phone");
    void takes.init();
    document.addEventListener("visibilitychange", catchUp);
    const unwatch = watchScreen();
    return () => {
      document.removeEventListener("visibilitychange", catchUp);
      unwatch();
    };
  });

  // What comes next is decided while this page sleeps, so the backend has to
  // know the list. Looking at another folder does not change it.
  let queue: string[] = [];
  $effect(() => {
    const songs = app.playlist.map((s) => s.id);
    if (songs.includes(app.song?.project.id ?? "")) queue = songs;
    // A recording ends with its song: it needs the song that is open.
    void api.setPlayQueue(queue, app.autoAdvance && !app.songHeld).catch(() => {});
  });

  /** Shows what happened while this page slept. */
  async function catchUp(): Promise<void> {
    if (document.visibilityState !== "visible") return;
    await app.followSong();
    // A song opened during a call has no sound output: open it again.
    if (app.canPlay || app.songHeld || app.loadingId !== null) return;
    await app.reopenSong(false);
  }

  $effect(() => {
    keepScreenOn(
      app.importing ||
        catalog.busy ||
        app.modelProgress !== null ||
        app.exportProgress !== null ||
        app.transport.playing ||
        app.transport.countingIn ||
        app.songHeld ||
        camera.showing,
    );
  });
</script>

<main class:wide={camera.showing}>
  {#if camera.showing}
    <PhoneCamera />
  {:else if microphone.choosing}
    <PhoneInput />
  {:else if app.view.kind === "song" && videoEditor.film}
    <PhoneVideoEdit film={videoEditor.film} />
  {:else if app.view.kind === "song" && app.song}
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
  main.wide {
    max-width: none;
  }
</style>
