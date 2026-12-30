<script lang="ts">
  // A topic of the guide, one card at a time. A finger moves them sideways,
  // the buttons below do the same within reach of the thumb.
  import { partsOf, textOf, type Topic, type TopicText } from "../../help/phone";
  import { i18n } from "../../i18n/index.svelte";
  import Icon from "../Icon.svelte";
  import HelpPicture from "./HelpPicture.svelte";

  let { topic, text, onclose }: { topic: Topic; text: TopicText; onclose: () => void } = $props();

  let cards = $state<HTMLElement>();
  let at = $state(0);
  const last = $derived(text.steps.length - 1);

  function follow(): void {
    if (cards?.clientWidth) at = Math.min(last, Math.max(0, Math.round(cards.scrollLeft / cards.clientWidth)));
  }

  function go(to: number): void {
    if (to > last) return onclose();
    const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    cards?.scrollTo({ left: to * cards.clientWidth, behavior: still ? "instant" : "smooth" });
  }
</script>

<header>
  <button class="icon" data-back aria-label={i18n.t("phone.back")} onclick={onclose}><Icon name="back" size={24} /></button>
  <h1>{text.title}</h1>
</header>

<div class="cards" bind:this={cards} onscroll={follow}>
  {#each text.steps as step, i (i)}
    {@const picture = topic.pictures[i]}
    <section aria-hidden={i !== at}>
      <div class="picture">{#if picture}<HelpPicture {picture} />{/if}</div>
      <p>
        {#each partsOf(textOf(step), i18n.t) as part, k (k)}{#if part.button}<strong>{part.text}</strong>{:else}{part.text}{/if}{/each}
      </p>
    </section>
  {/each}
</div>

<footer>
  <div class="dots" aria-hidden="true">
    {#each text.steps as _, i (i)}<i class:on={i === at}></i>{/each}
  </div>
  <span class="place" role="status">{i18n.t("phone.help.place", { n: at + 1, total: last + 1 })}</span>
  <div class="buttons">
    <button class="plain" disabled={at === 0} onclick={() => go(at - 1)}>{i18n.t("phone.help.previous")}</button>
    <button class="action" onclick={() => go(at + 1)}>{i18n.t(at === last ? "phone.help.done" : "phone.help.next")}</button>
  </div>
</footer>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px 16px 8px 4px;
    border-bottom: 1px solid var(--line);
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
  }
  h1 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 600;
  }
  .cards {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow-x: auto;
    overflow-y: hidden;
    overscroll-behavior-x: contain;
    scroll-snap-type: x mandatory;
    scrollbar-width: none;
  }
  .cards::-webkit-scrollbar {
    display: none;
  }
  section {
    flex: 0 0 100%;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 24px;
    padding: 16px;
    overflow-y: auto;
    scroll-snap-align: start;
    scroll-snap-stop: always;
  }
  /* The picture gives way to the text on a small phone or with large type. */
  .picture {
    flex: 1 1 200px;
    min-height: 150px;
    max-height: 320px;
    display: grid;
    align-items: center;
    padding: 12px 20px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg-raised);
    overflow: hidden;
  }
  p {
    flex: none;
    margin: 0;
    font-size: var(--fs-title);
    line-height: 1.55;
  }
  strong {
    color: var(--accent);
    font-weight: 600;
  }
  footer {
    position: relative;
    padding: 12px 16px calc(16px + env(safe-area-inset-bottom));
  }
  .dots {
    display: flex;
    justify-content: center;
    gap: 8px;
    margin-bottom: 16px;
  }
  i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--line-strong);
  }
  i.on {
    background: var(--accent);
  }
  /* The dots, for who hears the screen. */
  .place {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .buttons {
    display: flex;
    gap: 12px;
  }
  .buttons button {
    min-height: 52px;
    padding: 8px 16px;
    border-radius: var(--radius);
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .plain {
    flex: 1;
    border: 1px solid var(--line-strong);
    color: var(--text-dim);
  }
  .plain:disabled {
    visibility: hidden;
  }
  .action {
    flex: 2;
    background: var(--accent);
    color: var(--accent-ink);
  }
  .action:active {
    background: var(--accent-strong);
  }
</style>
