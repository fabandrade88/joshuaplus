<script lang="ts">
  // The phone app's screens. They share the store and the backend with the
  // desktop app; only the layout is different.
  import { onMount } from "svelte";
  import { api } from "../../api";
  import { app } from "../../app.svelte";
  import { keepScreenOn, watchScreen } from "../../screenLock";
  import PhoneAbout from "./PhoneAbout.svelte";
  import PhoneLibrary from "./PhoneLibrary.svelte";
  import PhoneSong from "./PhoneSong.svelte";

  onMount(() => {
    document.documentElement.classList.add("phone");
    const follow = () => void app.followSong();
    document.addEventListener("visibilitychange", follow);
    const unwatch = watchScreen();
    return () => {
      document.removeEventListener("visibilitychange", follow);
      unwatch();
    };
  });

  // What comes next is decided while this page sleeps, so the backend has to
  // know the list. Looking at another folder does not change it.
  let queue: string[] = [];
  $effect(() => {
    const songs = app.playlist.map((s) => s.id);
    if (songs.includes(app.song?.project.id ?? "")) queue = songs;
    void api.setPlayQueue(queue, app.autoAdvance).catch(() => {});
  });

  $effect(() => {
    keepScreenOn(app.importing || app.modelProgress !== null || app.transport.playing || app.transport.countingIn);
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
