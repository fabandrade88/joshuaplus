<script lang="ts">
  // One setting with a slider, in a panel.
  import { sliderFill } from "../../format";
  import type { Extra } from "../../phoneMix";

  let { extra }: { extra: Extra } = $props();
</script>

<label>
  <span class="name"><span>{extra.label}</span><span class="value tabular">{extra.text}</span></span>
  <input
    type="range"
    min={extra.min}
    max={extra.max}
    step="0.01"
    value={extra.value}
    aria-valuetext={extra.text}
    style={sliderFill(extra.value, extra.min, extra.max, 0)}
    oninput={(e) => extra.onchange(Number(e.currentTarget.value))}
  />
</label>

<style>
  .name {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }
  .value {
    color: var(--text-dim);
    font-size: var(--fs-small);
  }
  input {
    display: block;
    width: 100%;
  }
</style>
