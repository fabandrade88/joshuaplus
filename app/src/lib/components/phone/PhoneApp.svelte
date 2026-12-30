<script lang="ts">
  // The phone app's screens. They share the store and the backend with the
  // desktop app; only the layout is different.
  import { onMount, untrack } from "svelte";
  import { api } from "../../api";
  import { app } from "../../app.svelte";
  import { followBack } from "../../back";
  import { bars } from "../../bars.svelte";
  import { camera } from "../../camera.svelte";
  import { catalog } from "../../catalog.svelte";
  import { lists } from "../../lists.svelte";
  import { microphone } from "../../microphone.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import { keepScreenOn, watchScreen } from "../../screenLock";
  import { songScreen } from "../../songScreen.svelte";
  import { videoEditor } from "../../videoEditor.svelte";
  import PhoneAbout from "./PhoneAbout.svelte";
  import PhoneBars from "./PhoneBars.svelte";
  import PhoneCamera from "./PhoneCamera.svelte";
  import PhoneHelp from "./PhoneHelp.svelte";
  import PhoneInput from "./PhoneInput.svelte";
  import PhoneLibrary from "./PhoneLibrary.svelte";
  import PhoneList from "./PhoneList.svelte";
  import PhoneSong from "./PhoneSong.svelte";
  import PhoneVideoEdit from "./PhoneVideoEdit.svelte";

  let screens: HTMLElement;

  onMount(() => {
    document.documentElement.classList.add("phone");
    void takes.init();
    document.addEventListener("visibilitychange", catchUp);
    const unwatch = watchScreen();
    const stay = followBack(screens);
    return () => {
      document.removeEventListener("visibilitychange", catchUp);
      unwatch();
      stay();
    };
  });

  // What comes next is decided while this page sleeps, so the backend has to
  // know the list. Looking at another list does not change it.
  $effect(() => {
    const queue = lists.follow();
    // A recording ends with its song: it needs the song that is open.
    const goOn = app.autoAdvance && !app.songHeld;
    if (queue) void api.setPlayQueue(queue, goOn).catch(() => {});
  });

  /** Shows what happened while this page slept. */
  async function catchUp(): Promise<void> {
    if (document.visibilityState !== "visible") return;
    await app.followSong();
    // A song opened during a call has no sound output: open it again.
    if (app.canPlay || app.songHeld || app.loadingId !== null) return;
    await app.reopenSong(false);
  }

  const onSong = $derived(app.view.kind === "song");
  $effect(() => {
    if (!onSong) return;
    untrack(() => songScreen.enter(app.song?.project.id));
    return () => songScreen.leave(app.song?.project.id);
  });

  // Another screen begins at its top for a screen reader, not nowhere.
  const screen = $derived([app.view.kind, bars.showing, microphone.choosing, camera.showing, videoEditor.film === null].join());
  let shown = "";
  $effect(() => {
    if (shown && shown !== screen && document.activeElement === document.body) screens.focus({ preventScroll: true });
    shown = screen;
  });

  /** The playlist on the screen. */
  const list = $derived(app.view.kind === "folder" ? app.folderById(app.view.folder) : undefined);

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

<main bind:this={screens} class:wide={camera.showing} tabindex="-1">
  {#if camera.showing}
    <PhoneCamera />
  {:else if microphone.choosing}
    <PhoneInput />
  {:else if app.view.kind === "song" && app.song && bars.showing}
    <PhoneBars />
  {:else if app.view.kind === "song" && videoEditor.film}
    <PhoneVideoEdit film={videoEditor.film} />
  {:else if app.view.kind === "song" && app.song}
    <PhoneSong />
  {:else if app.view.kind === "about"}
    <PhoneAbout />
  {:else if app.view.kind === "help"}
    <PhoneHelp />
  {:else if list}
    {#key list.id}<PhoneList {list} />{/key}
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
  main:focus {
    outline: none;
  }
  main.wide {
    max-width: none;
  }
</style>
