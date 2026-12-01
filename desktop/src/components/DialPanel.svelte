<script lang="ts">
  // The dial in the sidebar: a small copy of the on-screen dial. Click a slice to set what it
  // does; while the real dial is open, the slice being aimed at lights here too.
  import { fade } from "svelte/transition";
  import type { Control, DialView } from "../lib/api";

  let {
    dial,
    control,
    enabled,
    onedit,
  }: { dial: DialView; control: Control; enabled: boolean; onedit: (slice: number) => void } = $props();

  const C = 100;
  const R_OUT = 96;
  const R_IN = 34;
  const GAP = 2;
  const R_LABEL = 66;

  const pt = (r: number, deg: number) => {
    const a = (deg * Math.PI) / 180;
    return [C + r * Math.sin(a), C - r * Math.cos(a)];
  };
  function slicePath(i: number) {
    const a0 = i * 45 - 22.5 + GAP;
    const a1 = i * 45 + 22.5 - GAP;
    const [x0, y0] = pt(R_OUT, a0);
    const [x1, y1] = pt(R_OUT, a1);
    const [x2, y2] = pt(R_IN, a1);
    const [x3, y3] = pt(R_IN, a0);
    return `M${x0} ${y0} A${R_OUT} ${R_OUT} 0 0 1 ${x1} ${y1} L${x2} ${y2} A${R_IN} ${R_IN} 0 0 0 ${x3} ${y3} Z`;
  }
  // Short enough for the small slices: common words abbreviated, then cut to fit.
  const ABBR: Record<string, string> = { volume: "Vol", previous: "Prev", desktop: "desk", mode: "", open: "" };
  const short = (l: string) => {
    const w = l.split(" ").map((x) => ABBR[x.toLowerCase()] ?? x).filter(Boolean).join(" ") || l;
    return w.length <= 10 ? w : w.slice(0, 9) + "…";
  };

  let hover = $state<number | null>(null);
  const lit = $derived(dial.open ? dial.lit : null);
  const caption = $derived(
    hover !== null
      ? (dial.slices[hover]?.label ?? "Empty: click to set")
      : dial.open && lit !== null
        ? (dial.slices[lit]?.label ?? "Empty")
        : null,
  );
  const hint = $derived(
    !enabled
      ? "The dial is off (Tune → Dial)."
      : control.cursor || control.scrolling
        ? "Hold an open palm to leave this mode, then pinch for the dial."
        : control.engaged
          ? "Pinch and hold, move towards a slice, let go to run it. Let go in the middle to cancel."
          : "Hold an open palm to start, then pinch and hold to open the dial.",
  );
</script>

<section>
  <div class="head">
    <h2>Dial</h2>
    {#if dial.open}<span class="live" in:fade={{ duration: 150 }}>Open</span>{/if}
  </div>
  {#key hint}
    <p class="hint" in:fade={{ duration: 180 }}>{hint}</p>
  {/key}
  <div class="dial" class:off={!enabled}>
    <svg viewBox="0 0 200 200" role="group" aria-label="Dial slices">
      {#each dial.slices as s, i (i)}
        {@const [lx, ly] = pt(R_LABEL, i * 45)}
        <g
          class="slice"
          class:lit={lit === i}
          class:empty={!s}
          class:problem={!!s?.problem}
          role="button"
          tabindex="0"
          aria-label={s ? `Edit ${s.label}` : "Set an empty slice"}
          onclick={() => onedit(i)}
          onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onedit(i)}
          onpointerenter={() => (hover = i)}
          onpointerleave={() => hover === i && (hover = null)}
        >
          <path d={slicePath(i)} />
          <text x={lx} y={ly}>{s ? short(s.label) : "+"}</text>
        </g>
      {/each}
      <circle class="hub" cx={C} cy={C} r={R_IN - 5} />
    </svg>
  </div>
  <p class="caption">
    {#key caption}<span in:fade={{ duration: 120 }}>{caption ?? " "}</span>{/key}
  </p>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  h2 {
    margin: 0 0 0 4px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-3);
  }
  .live {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent);
  }
  .hint {
    margin: 0 4px;
    color: var(--fg-3);
    font-size: 12px;
    line-height: 1.45;
  }
  .dial {
    display: grid;
    place-items: center;
    padding: 4px 0 0;
    transition: opacity 200ms var(--ease);
  }
  .dial.off {
    opacity: 0.45;
  }
  svg {
    width: min(200px, 100%);
    height: auto;
    overflow: visible;
  }
  .slice {
    cursor: pointer;
    outline: none;
  }
  .slice path {
    fill: color-mix(in srgb, var(--fg-1) 6%, transparent);
    stroke: color-mix(in srgb, var(--fg-1) 9%, transparent);
    transform-origin: 100px 100px;
    transition:
      fill 140ms var(--ease),
      transform 180ms var(--spring);
  }
  .slice:hover path,
  .slice:focus-visible path {
    fill: color-mix(in srgb, var(--fg-1) 12%, transparent);
  }
  .slice:active path {
    transform: scale(0.97);
  }
  .slice.lit path {
    fill: var(--accent);
  }
  .slice.empty path {
    fill: transparent;
    stroke-dasharray: 2 3;
  }
  .slice.problem path {
    fill: color-mix(in srgb, var(--danger) 16%, transparent);
  }
  text {
    font: 600 9.5px/1 var(--display);
    fill: var(--fg-2);
    text-anchor: middle;
    dominant-baseline: middle;
    pointer-events: none;
    transition: fill 140ms var(--ease);
  }
  .slice.empty text {
    fill: var(--fg-4);
    font-size: 13px;
  }
  .slice.lit text {
    fill: var(--accent-ink);
  }
  .hub {
    fill: var(--bg-1);
    stroke: var(--line-2);
  }
  .caption {
    margin: 0;
    min-height: 16px;
    text-align: center;
    color: var(--fg-2);
    font-size: 12px;
  }
</style>
