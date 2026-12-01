<script lang="ts">
  // The on-screen indicator, in its own transparent, click-through window. It shows while control
  // is on (and what mode it's in), the engage ring while the palm is held, and flashes each
  // gesture that fires. In standby it stays out of the way.
  import { onMount } from "svelte";
  import { fly, fade } from "svelte/transition";
  import { getControl, gestureLabel, onControl, onFired, type Control, type Fired } from "../lib/api";

  let control = $state<Control | null>(null);
  let flash = $state<(Fired & { n: number }) | null>(null);
  // Briefly shows "Off" / "Paused" after control stops, then hides.
  let lingering = $state<string | null>(null);
  let n = 0;
  let flashTimer: ReturnType<typeof setTimeout> | undefined;
  let lingerTimer: ReturnType<typeof setTimeout> | undefined;

  const mode = $derived(
    !control
      ? null
      : control.paused
        ? "Paused"
        : control.dragging
          ? "Dragging"
          : control.cursor
            ? "Cursor"
            : control.scrolling
              ? "Scrolling"
              : control.engaged
                ? "Active"
                : null,
  );
  const holding = $derived(!!control && !control.paused && control.progress > 0);
  const label = $derived(mode ?? (holding ? (control?.engaged ? "Hold to stop" : "Hold to start") : lingering));
  const visible = $derived(!!label || !!flash);

  function receive(c: Control) {
    const was = control;
    control = c;
    clearTimeout(lingerTimer);
    if (was && (was.engaged || was.paused !== c.paused) && !c.engaged) {
      lingering = c.paused ? "Paused" : "Off";
      lingerTimer = setTimeout(() => (lingering = null), 1200);
    } else if (c.engaged) {
      lingering = null;
    }
  }

  onMount(() => {
    const offs: (() => void)[] = [];
    getControl().then(receive);
    onControl(receive).then((o) => offs.push(o));
    onFired((f) => {
      n += 1;
      flash = { ...f, n };
      clearTimeout(flashTimer);
      flashTimer = setTimeout(() => (flash = null), f.error ? 2000 : 1000);
    }).then((o) => offs.push(o));
    return () => offs.forEach((o) => o());
  });
</script>

<div class="anchor">
  {#if visible}
    <div
      class="pill"
      class:on={control?.engaged}
      class:paused={control?.paused}
      class:cursor={control?.cursor}
      transition:fly={{ y: -10, duration: 220, opacity: 0 }}
    >
      <span class="lamp" style="--p: {holding ? control?.progress : control?.engaged ? 1 : 0}">
        <svg viewBox="0 0 20 20"><circle cx="10" cy="10" r="8" pathLength="1" /></svg>
      </span>
      <span class="text">
        {#key label}
          <span class="mode" in:fade={{ duration: 150 }}>{label ?? ""}</span>
        {/key}
        {#if flash}
          {#key flash.n}
            <span class="fired" class:error={!!flash.error} in:fly={{ y: 6, duration: 180 }}>
              {gestureLabel(flash.gesture)} → {flash.error ? "can't run" : flash.action}
            </span>
          {/key}
        {/if}
      </span>
    </div>
  {/if}
</div>

<style>
  .anchor {
    position: fixed;
    inset: 0;
    display: flex;
    align-items: flex-start;
    justify-content: flex-end;
    padding: 4px;
  }
  .pill {
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 100%;
    padding: 9px 16px 9px 10px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--bg-2) 92%, transparent);
    border: 1px solid var(--line-2);
    box-shadow: 0 6px 18px -6px rgb(0 0 0 / 0.45);
    transition:
      border-color 200ms var(--ease),
      background 200ms var(--ease);
  }
  .pill.on {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  .pill.paused {
    border-color: color-mix(in srgb, var(--warn) 45%, transparent);
  }
  .lamp {
    flex: none;
    position: relative;
    width: 20px;
    height: 20px;
  }
  .lamp svg {
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
  }
  circle {
    fill: none;
    stroke: var(--accent);
    stroke-width: 3;
    stroke-linecap: round;
    stroke-dasharray: var(--p) 1;
    transition: stroke-dasharray 120ms linear;
  }
  /* The dot in the middle: grey on standby, mint when on, amber when paused. */
  .lamp::after {
    content: "";
    position: absolute;
    inset: 6px;
    border-radius: 50%;
    background: var(--fg-4);
    transition:
      background 200ms var(--ease),
      scale 260ms var(--spring);
  }
  .pill.on .lamp::after {
    background: var(--accent);
    scale: 1.1;
  }
  .pill.cursor .lamp::after {
    border-radius: 2px;
    rotate: 45deg;
  }
  .pill.paused .lamp::after {
    background: var(--warn);
    border-radius: 2px;
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .mode {
    font: 600 13px/1.25 var(--display);
    color: var(--fg-1);
    white-space: nowrap;
  }
  .fired {
    font-size: 12px;
    line-height: 1.3;
    color: var(--accent);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .fired.error {
    color: var(--danger);
  }
</style>
