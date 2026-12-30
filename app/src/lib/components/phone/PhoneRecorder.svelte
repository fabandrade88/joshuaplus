<script lang="ts">
  // Takes the place of the transport from the count-in until the recording is
  // saved. While the microphone is open this is always on the screen (App
  // Review Guideline 2.5.14).
  import { app } from "../../app.svelte";
  import { formatTime, peakToMeter } from "../../format";
  import { i18n } from "../../i18n/index.svelte";
  import { takes } from "../../phoneTakes.svelte";
  import Icon from "../Icon.svelte";

  const listening = $derived(takes.phase === "recording");
  const status = $derived(
    takes.phase === "starting"
      ? i18n.t("phone.record.preparing")
      : takes.phase === "saving"
        ? i18n.t("phone.record.saving")
        : app.transport.countingIn
          ? i18n.t("phone.record.countIn")
          : i18n.t("phone.record.running"),
  );
  const level = $derived(listening ? peakToMeter(app.inputLevels[0] ?? 0) : 0);
</script>

<footer class:listening>
  {#if listening && takes.source?.lowQuality}<p>{i18n.t("phone.record.lowQuality")}</p>{/if}
  <div class="row">
    <span class="dot" aria-hidden="true"></span>
    <span class="status" role="status">{status}</span>
    {#if listening && !app.transport.countingIn}<span class="time tabular">{formatTime(takes.elapsedSecs)}</span>{/if}
  </div>
  {#if listening && takes.source?.text}<span class="source">{takes.source.text}</span>{/if}
  <div class="level" role="meter" aria-label={i18n.t("phone.record.level")} aria-valuemin="0" aria-valuemax="1" aria-valuenow={level}>
    <span style={`width:${level * 100}%`}></span>
  </div>
  <button disabled={!listening} onclick={() => takes.stop()}><Icon name="stop" size={24} fill />{i18n.t("phone.record.stop")}</button>
</footer>

<style>
  footer {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px calc(12px + env(safe-area-inset-bottom));
    border-top: 2px solid var(--line-strong);
    background: var(--bg-raised);
  }
  footer.listening {
    border-color: var(--danger);
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .dot {
    flex: none;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--line-strong);
  }
  .listening .dot {
    background: var(--danger);
    animation: pulse 1.2s ease-in-out infinite alternate;
  }
  @keyframes pulse {
    to {
      opacity: 0.35;
    }
  }
  .status {
    flex: 1;
    min-width: 0;
    font-weight: 600;
  }
  .time {
    font-size: var(--fs-title);
  }
  .source {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  .level {
    height: 6px;
    background: var(--line-strong);
  }
  .level span {
    display: block;
    height: 100%;
    background: var(--ok);
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    min-height: 64px;
    border-radius: var(--radius-l);
    background: var(--danger);
    color: var(--accent-ink);
    font-weight: 600;
  }
  button:disabled {
    background: var(--bg-active);
    color: var(--text-faint);
  }
</style>
