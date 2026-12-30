<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { app } from "../../app.svelte";
  import { i18n } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/en";
  import Icon from "../Icon.svelte";
  import Logo from "../Logo.svelte";

  const REPO = "https://github.com/fabandrade88/joshuaplus";
  const MAIL = "suporte@automacao247.com";
  const LINKS: [MessageKey, string][] = [
    ["phone.privacyPolicy", `${REPO}/blob/main/PRIVACY.md`],
    ["phone.licenses", `${REPO}/blob/main/THIRD_PARTY_LICENSES.md`],
  ];
</script>

<header>
  <button data-back aria-label={i18n.t("phone.back")} onclick={() => (app.view = { kind: "help" })}><Icon name="back" size={24} /></button>
  <h1>{i18n.t("phone.about")}</h1>
</header>

<div class="scroll">
  <Logo />
  <p class="dim">{i18n.t("settings.version", { v: app.info?.version ?? "" })}</p>
  <h2>{i18n.t("phone.privacy")}</h2>
  <p>{i18n.t("phone.privacyBody")}</p>
  <ul>
    <!-- The address itself: not every phone has an app for mail. -->
    <li>
      <button class="link" onclick={() => openUrl(`mailto:${MAIL}`).catch(() => undefined)}>
        <span>{i18n.t("phone.support")}<span class="mail">{MAIL}</span></span><span aria-hidden="true">↗</span>
      </button>
    </li>
    {#each LINKS as [label, url] (url)}
      <li><button class="link" onclick={() => openUrl(url)}>{i18n.t(label)}<span aria-hidden="true">↗</span></button></li>
    {/each}
  </ul>
  <p class="dim">© 2026 Fabricio O. de Andrade · {i18n.t("about.licenseText")}</p>
</div>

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
  h2 {
    margin: 12px 0 0;
    font-size: var(--fs-emph);
    font-weight: 600;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 16px calc(24px + env(safe-area-inset-bottom));
  }
  p {
    margin: 10px 0;
    line-height: 1.5;
  }
  .dim {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  ul {
    margin: 16px 0;
    padding: 0;
    list-style: none;
    border-top: 1px solid var(--line);
  }
  li {
    border-bottom: 1px solid var(--line);
  }
  .link {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    min-height: 52px;
    text-align: left;
  }
  .mail {
    display: block;
    color: var(--text-dim);
    font-size: var(--fs-small);
    user-select: text;
    -webkit-user-select: text;
  }
</style>
