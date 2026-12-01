<script lang="ts">
  // The dial, in its own transparent, click-through window in the middle of the screen. Pinch and
  // hold opens it, the hand's direction lights a slice, letting go runs it. The dot shows where the
  // hand is aiming; letting go inside the middle circle cancels.
  import { onMount } from "svelte";
  import { getDial, onDial, type DialView } from "../lib/api";

  const C = 230;
  const R_OUT = 200;
  const R_IN = 80;
  const R_LABEL = 142;
  const GAP = 1.4;

  // What's drawn. It isn't cleared when the dial closes, so the closing animation still shows the
  // slice that ran.
  let view = $state<DialView | null>(null);
  let visible = $state(false);
  let chose = $state<number | null>(null);
  let closeTimer: ReturnType<typeof setTimeout> | undefined;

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
  // Up to two lines, split at the space nearest the middle.
  function lines(label: string): string[] {
    if (label.length <= 11 || !label.includes(" ")) return [label.length > 14 ? label.slice(0, 13) + "…" : label];
    const mid = label.length / 2;
    let best = -1;
    for (let i = 0; i < label.length; i++) if (label[i] === " " && (best < 0 || Math.abs(i - mid) < Math.abs(best - mid))) best = i;
    const cut = (s: string) => (s.length > 14 ? s.slice(0, 13) + "…" : s);
    return [cut(label.slice(0, best)), cut(label.slice(best + 1))];
  }

  const lit = $derived(chose ?? view?.lit ?? null);
  const centreLabel = $derived(lit != null ? (view?.slices[lit]?.label ?? "Empty") : view?.name ?? "");
  const dot = $derived.by(() => {
    const [x, y] = view?.aim ?? [0, 0];
    return [C + x * R_IN, C + y * R_IN];
  });

  function receive(d: DialView) {
    if (d.open) {
      clearTimeout(closeTimer);
      chose = null;
      view = d;
      visible = d.shown;
    } else if (visible) {
      // Closing: hold the chosen slice lit for its pulse, then fade.
      chose = d.chose;
      visible = false;
    } else {
      view = { ...d, slices: d.slices };
    }
  }

  onMount(() => {
    let off: (() => void) | undefined;
    getDial().then(receive);
    onDial(receive).then((o) => (off = o));
    return () => off?.();
  });
</script>

{#if view}
  <div class="stage" class:visible class:chose={chose != null}>
    <svg viewBox="0 0 460 460" width="460" height="460" aria-hidden="true">
      <defs>
        <filter id="glow" x="-20%" y="-20%" width="140%" height="140%">
          <feGaussianBlur stdDeviation="6" />
        </filter>
      </defs>
      <circle class="backdrop" cx={C} cy={C} r={R_OUT + 8} />
      {#each view.slices as s, i (i)}
        <g class="slice" class:lit={lit === i} class:empty={!s} class:problem={!!s?.problem} style="--a: {i * 45}deg">
          <path d={slicePath(i)} />
          {#if s}
            {@const [lx, ly] = pt(R_LABEL, i * 45)}
            {@const ls = lines(s.label)}
            <text x={lx} y={ly - (ls.length - 1) * 8}>
              {#each ls as l, j (j)}
                <tspan x={lx} dy={j ? 16 : 0}>{l}</tspan>
              {/each}
            </text>
            {#if s.repeat}
              {@const [rx, ry] = pt(R_OUT - 16, i * 45)}
              <text class="hold" x={rx} y={ry}>hold</text>
            {/if}
          {/if}
        </g>
      {/each}
      <circle class="hub" cx={C} cy={C} r={R_IN - 10} />
      {#key centreLabel}
        <text class="centre" x={C} y={C}>{centreLabel}</text>
      {/key}
      <circle class="dot-glow" cx={dot[0]} cy={dot[1]} r="12" filter="url(#glow)" />
      <circle class="dot" cx={dot[0]} cy={dot[1]} r="6" />
    </svg>
  </div>
{/if}

<style>
  .stage {
    position: fixed;
    inset: 0;
    display: grid;
    place-items: center;
    opacity: 0;
    scale: 0.86;
    pointer-events: none;
    transition:
      opacity 160ms var(--ease),
      scale 160ms var(--ease);
  }
  .stage.visible {
    opacity: 1;
    scale: 1;
    transition:
      opacity 180ms var(--ease),
      scale 260ms var(--spring);
  }
  /* A slice ran: a short pulse, then the fade. */
  .stage.chose {
    transition:
      opacity 220ms var(--ease) 140ms,
      scale 220ms var(--ease) 140ms;
  }
  svg {
    overflow: visible;
  }
  .backdrop {
    fill: color-mix(in srgb, var(--bg-2) 72%, transparent);
    stroke: var(--line-2);
  }
  .slice path {
    fill: color-mix(in srgb, var(--fg-1) 7%, transparent);
    stroke: color-mix(in srgb, var(--fg-1) 10%, transparent);
    stroke-width: 1;
    transform-origin: 230px 230px;
    transition:
      fill 140ms var(--ease),
      transform 200ms var(--spring);
  }
  .slice.lit path {
    fill: var(--accent);
    stroke: transparent;
    transform: translate(calc(sin(var(--a)) * 8px), calc(cos(var(--a)) * -8px));
  }
  .stage.chose .slice.lit path {
    animation: pulse 260ms var(--ease);
  }
  @keyframes pulse {
    40% {
      fill: color-mix(in srgb, var(--accent) 70%, white);
    }
  }
  .slice.empty path {
    fill: color-mix(in srgb, var(--fg-1) 3%, transparent);
    stroke-dasharray: 3 4;
  }
  .slice.problem path {
    fill: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  text {
    font: 600 13px/1 var(--display);
    fill: var(--fg-1);
    text-anchor: middle;
    dominant-baseline: middle;
    transition: fill 140ms var(--ease);
  }
  .slice text {
    transform-origin: 230px 230px;
    transition:
      fill 140ms var(--ease),
      transform 200ms var(--spring);
  }
  .slice.lit text {
    fill: var(--accent-ink);
    transform: translate(calc(sin(var(--a)) * 8px), calc(cos(var(--a)) * -8px));
  }
  .hold {
    font: 500 10px/1 var(--display);
    fill: var(--fg-3);
    letter-spacing: 0.04em;
  }
  .hub {
    fill: color-mix(in srgb, var(--bg-2) 92%, transparent);
    stroke: var(--line-2);
  }
  .centre {
    font-size: 14px;
    fill: var(--fg-1);
    animation: rise 160ms var(--ease);
  }
  @keyframes rise {
    from {
      opacity: 0;
      translate: 0 4px;
    }
  }
  .dot {
    fill: var(--fg-1);
    transition:
      cx 60ms linear,
      cy 60ms linear;
  }
  .dot-glow {
    fill: var(--accent);
    opacity: 0.6;
    transition:
      cx 60ms linear,
      cy 60ms linear;
  }
</style>
