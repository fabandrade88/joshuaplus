<script lang="ts">
  // How to use the app: a short list of topics. Each opens as cards.
  import { app } from "../../app.svelte";
  import { TOPICS, phoneHelp, topicOf } from "../../help/phone";
  import { i18n } from "../../i18n/index.svelte";
  import Icon from "../Icon.svelte";
  import HelpCards from "./HelpCards.svelte";

  const texts = $derived(phoneHelp[i18n.locale]);
  const topic = $derived(app.view.kind === "help" ? topicOf(app.view.topic) : undefined);
</script>

{#if topic}
  {#key topic.id}<HelpCards {topic} text={texts[topic.id]} onclose={() => (app.view = { kind: "help" })} />{/key}
{:else}
  <header>
    <button data-back aria-label={i18n.t("phone.back")} onclick={() => app.goHome()}><Icon name="back" size={24} /></button>
    <h1>{i18n.t("phone.help.title")}</h1>
  </header>
  <div class="scroll">
    <ul>
      {#each TOPICS as t (t.id)}
        <li>
          <button class="topic" onclick={() => (app.view = { kind: "help", topic: t.id })}>
            <span class="picture" style={`--c:${t.color}`}><Icon name={t.icon} size={22} /></span>
            <span class="text">
              <span class="name">{texts[t.id].title}</span>
              <span class="line">{texts[t.id].line}</span>
            </span>
            <span class="arrow"><Icon name="back" size={18} /></span>
          </button>
        </li>
      {/each}
    </ul>
    <button class="about" onclick={() => (app.view = { kind: "about" })}>
      <span>{i18n.t("phone.about")}</span><span class="arrow"><Icon name="back" size={18} /></span>
    </button>
  </div>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px 16px 8px 4px;
    border-bottom: 1px solid var(--line);
  }
  header button {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
  }
  h1 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 600;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 16px calc(24px + env(safe-area-inset-bottom));
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    border-bottom: 1px solid var(--line);
  }
  .topic {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
    min-height: 72px;
    padding: 10px 0;
    text-align: left;
  }
  .topic:active,
  .about:active {
    background: var(--bg-hover);
  }
  .picture {
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--bg-panel);
    color: var(--c);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .name {
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .line {
    color: var(--text-dim);
    font-size: var(--fs-small);
    line-height: 1.4;
  }
  .arrow {
    display: grid;
    flex: none;
    color: var(--text-dim);
    transform: rotate(180deg);
  }
  .about {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    min-height: 52px;
    margin-top: 16px;
    color: var(--text-dim);
    text-align: left;
  }
</style>
