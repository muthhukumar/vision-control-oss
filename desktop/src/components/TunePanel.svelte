<script lang="ts">
  import { onMount } from "svelte";
  import { fade, fly, slide } from "svelte/transition";
  import {
    gestureLabel,
    getGestureConfig,
    onConfigReloaded,
    onHand,
    setGestureConfig,
    type GestureConfig,
    type Hand,
  } from "../lib/api";
  import Icon from "./Icon.svelte";

  let { onclose, onsaved }: { onclose: () => void; onsaved: () => void } = $props();

  let cfg = $state<GestureConfig | null>(null);
  let hand = $state<Hand | null>(null);
  let saved = $state(false);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let savedTimer: ReturnType<typeof setTimeout> | undefined;

  const FINGERS = ["Thumb", "Index", "Middle", "Ring", "Pinky"];
  const m = $derived(hand?.metrics ?? null);
  const t = $derived(cfg?.gestures.tuning);
  const mo = $derived(cfg?.gestures.motion);

  // Every change saves shortly after the last slider move, and applies at once.
  function changed() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      if (!cfg) return;
      await setGestureConfig($state.snapshot(cfg.gestures), $state.snapshot(cfg.mappings));
      onsaved();
      saved = true;
      clearTimeout(savedTimer);
      savedTimer = setTimeout(() => (saved = false), 1200);
    }, 250);
  }

  function reset() {
    if (!cfg) return;
    const hotkey = cfg.gestures.pause_hotkey;
    cfg.gestures = { ...structuredClone(cfg.defaults), pause_hotkey: hotkey };
    // Keep the mappings themselves; only their timing goes back to the defaults.
    for (const mp of cfg.mappings) {
      const d = cfg.default_mappings.find((x) => x.gesture === mp.gesture);
      if (d) Object.assign(mp, { trigger: d.trigger, delay_ms: d.delay_ms, interval_ms: d.interval_ms, cooldown_ms: d.cooldown_ms });
    }
    changed();
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === "Escape") onclose();
  }

  onMount(() => {
    let off: (() => void) | undefined;
    const offs: (() => void)[] = [];
    getGestureConfig().then((c) => (cfg = c));
    // config.json edited by hand: show what's running now.
    onConfigReloaded(() => getGestureConfig().then((c) => (cfg = c))).then((o) => offs.push(o));
    onHand((h) => {
      // Keep the last reading on screen while the hand is out of view.
      if (h.metrics) {
        hand = h;
        lastHandAt = performance.now();
        if (calib?.phase === "step" && performance.now() - calib.started >= SETTLE_MS) calib.samples.push(h.metrics.pinch_gap);
      }
      else if (hand) hand = { ...hand, pose: null };
    }).then((o) => (off = o));
    window.addEventListener("keydown", onkey);
    return () => {
      off?.();
      offs.forEach((o) => o());
      window.removeEventListener("keydown", onkey);
      clearTimeout(saveTimer);
      clearInterval(calibTimer);
    };
  });

  const deg = (v: number) => `${Math.round(v)}°`;

  // ---- pinch calibration: two short holds, then the threshold goes between them ----
  const SETTLE_MS = 800;
  const COLLECT_MS = 1500;
  const STEPS = [
    { title: "Touch your thumb and index fingertips", help: "Hold them together, as if picking up a grain of rice." },
    { title: "Now open them a finger's width apart", help: "Keep the rest of your hand as it was." },
  ];
  type Calib =
    | { phase: "step"; step: number; started: number; samples: number[]; touching?: number; progress: number; seeing: boolean }
    | { phase: "done"; touching: number; apart: number; threshold: number }
    | { phase: "failed"; reason: string };
  let calib = $state<Calib | null>(null);
  let calibTimer: ReturnType<typeof setInterval> | undefined;
  let lastHandAt = 0;

  /** The value below which `p` of the samples fall. */
  const quantile = (xs: number[], p: number) => {
    const s = [...xs].sort((a, b) => a - b);
    return s[Math.min(s.length - 1, Math.floor(p * s.length))];
  };

  function startCalibration() {
    clearInterval(calibTimer);
    calib = { phase: "step", step: 0, started: performance.now(), samples: [], progress: 0, seeing: true };
    calibTimer = setInterval(tickCalibration, 50);
  }
  function stopCalibration() {
    clearInterval(calibTimer);
    calib = null;
  }
  function tickCalibration() {
    if (calib?.phase !== "step") return clearInterval(calibTimer);
    const now = performance.now();
    // The clock only runs while the hand is in view.
    calib.seeing = now - lastHandAt <= 200;
    if (!calib.seeing) {
      calib.started += 50;
      return;
    }
    const elapsed = now - calib.started;
    calib.progress = Math.min(1, elapsed / (SETTLE_MS + COLLECT_MS));
    if (elapsed < SETTLE_MS + COLLECT_MS) return;
    if (calib.samples.length < 10) {
      calib = { phase: "failed", reason: "Mudra couldn't see your hand well enough. Try again with your hand in the middle of the view." };
      return clearInterval(calibTimer);
    }
    if (calib.step === 0) {
      // A generous "touching": most touching frames must count as a pinch.
      calib = { phase: "step", step: 1, started: now, samples: [], touching: quantile(calib.samples, 0.85), progress: 0, seeing: true };
      return;
    }
    const touching = calib.touching!;
    // A strict "apart": almost no apart frames may count.
    const apart = quantile(calib.samples, 0.1);
    clearInterval(calibTimer);
    if (apart < touching * 1.25 + 0.02) {
      calib = {
        phase: "failed",
        reason: "Touching and apart looked almost the same. Turn your hand so the camera sees the gap between thumb and index, then try again.",
      };
      return;
    }
    // Nearer the touching side: a pinch has to be meant.
    const threshold = Math.round((touching + (apart - touching) * 0.4) * 100) / 100;
    calib = { phase: "done", touching, apart, threshold };
    if (cfg) {
      cfg.gestures.tuning.pinch_gap = Math.min(0.7, Math.max(0.08, threshold));
      changed();
    }
  }
</script>

{#snippet slider(label: string, value: number, min: number, max: number, step: number, unit: string, set: (v: number) => void, help?: string)}
  <label class="slider">
    <span class="row">
      <span class="name">{label}</span>
      <span class="val mono">{unit === "x" ? value.toFixed(2) : Math.round(value)}{unit === "x" ? "" : unit}</span>
    </span>
    <input
      type="range"
      {min}
      {max}
      {step}
      {value}
      style="--p: {((value - min) / (max - min)) * 100}%"
      oninput={(e) => {
        set(Number((e.currentTarget as HTMLInputElement).value));
        changed();
      }}
    />
    {#if help}<span class="help">{help}</span>{/if}
  </label>
{/snippet}

{#snippet toggle(label: string, on: boolean, set: (v: boolean) => void, help?: string)}
  <button
    class="switch"
    role="switch"
    aria-checked={on}
    onclick={() => {
      set(!on);
      changed();
    }}
  >
    <span class="text">
      <span class="name">{label}</span>
      {#if help}<span class="help">{help}</span>{/if}
    </span>
    <span class="knob" class:on></span>
  </button>
{/snippet}

<div class="scrim" onclick={onclose} transition:fade={{ duration: 200 }} role="presentation"></div>
<aside class="panel" transition:fly={{ x: 380, duration: 260, opacity: 1 }} aria-label="Tune gestures">
  <header>
    <h2>Tune gestures</h2>
    {#if saved}<span class="saved" transition:fade={{ duration: 150 }}>Saved</span>{/if}
    <button class="ghost" onclick={reset} title="Back to the defaults">Reset</button>
    <button class="icon" onclick={onclose} title="Close (Esc)"><Icon name="close" size={16} /></button>
  </header>

  <div class="scroll">
    <section class="live">
      <h3>Live reading</h3>
      {#if m && t}
        <div class="pose">
          <span>{hand?.pose ? gestureLabel(hand.pose) : "No pose"}</span>
          <span class="dim">{hand?.handedness === "left" ? "Left hand" : "Right hand"}</span>
        </div>
        <div class="bends">
          {#each m.bends as b, i}
            {@const state = hand?.fingers?.[i] ?? "half"}
            <div class="bend">
              <span class="bar"><i class={state} style="height: {Math.max(8, Math.min(100, ((b - 40) / 140) * 100))}%"></i></span>
              <span class="mono">{deg(b)}</span>
              <span class="dim">{FINGERS[i]}</span>
            </div>
          {/each}
        </div>
        <dl>
          <dt>Hand direction</dt>
          <dd class:ok={Math.abs(m.hand_angle) <= t.palm_up_tolerance} class:off={!t.palm_up_only}>
            {deg(Math.abs(m.hand_angle))} {m.hand_angle < 0 ? "left of" : "right of"} up
          </dd>
          <dt>Thumb direction</dt>
          <dd class:ok={m.thumb_angle <= t.thumb_tolerance || m.thumb_angle >= 180 - t.thumb_tolerance}>
            {m.thumb_angle <= 90 ? `${deg(m.thumb_angle)} from up` : `${deg(180 - m.thumb_angle)} from down`}
          </dd>
          <dt>Thumb–index gap</dt>
          <dd class:ok={m.pinch_gap < t.pinch_gap}>{m.pinch_gap.toFixed(2)} palm</dd>
          <dt>Facing the camera</dt>
          <dd class:ok={m.palm_facing} class:off={!t.palm_facing_only}>{m.palm_facing ? "Palm" : "Back of hand"}</dd>
        </dl>
      {:else}
        <p class="empty" in:fade={{ duration: 180 }}>Show your hand to the camera to see what Mudra measures. Green means it passes the current setting.</p>
      {/if}
    </section>

    {#if cfg && t}
      <section in:fade={{ duration: 200 }}>
        <h3>Turning on</h3>
        {@render slider("Hold open palm for", cfg.gestures.engage_hold_ms, 300, 3000, 50, " ms", (v) => (cfg!.gestures.engage_hold_ms = v))}
        {@render toggle("Only with fingers pointing up", t.palm_up_only, (v) => (cfg!.gestures.tuning.palm_up_only = v), "A hand resting at your side won't count as an open palm.")}
        {#if t.palm_up_only}
          <div transition:slide={{ duration: 200 }}>
            {@render slider("Allowed lean from straight up", t.palm_up_tolerance, 10, 90, 1, "°", (v) => (cfg!.gestures.tuning.palm_up_tolerance = v))}
          </div>
        {/if}
        {@render toggle("Only with the palm facing the camera", t.palm_facing_only, (v) => (cfg!.gestures.tuning.palm_facing_only = v), "Ignores the back of your hand. Check “Facing the camera” above reads right first.")}
        {@render slider("Turn off after no hand for", cfg.gestures.auto_off_s, 2, 30, 1, " s", (v) => (cfg!.gestures.auto_off_s = v))}
      </section>

      <section>
        <h3>Timing</h3>
        {@render slider("Hold a pose before it counts", cfg.gestures.pose_hold_ms, 100, 1000, 25, " ms", (v) => (cfg!.gestures.pose_hold_ms = v), "Longer is steadier but slower.")}
        {@render slider("Quiet time after an action", cfg.gestures.release_gap_ms, 0, 2000, 50, " ms", (v) => (cfg!.gestures.release_gap_ms = v), "Once you let go of a pose that fired, other poses wait this long, so relaxing your hand doesn't trigger anything.")}
      </section>

      <section>
        <h3>Poses</h3>
        {@render slider("Thumbs up/down: allowed lean", t.thumb_tolerance, 20, 89, 1, "°", (v) => (cfg!.gestures.tuning.thumb_tolerance = v))}
        {@render slider("Pinch: fingertips closer than", t.pinch_gap, 0.08, 0.7, 0.01, "x", (v) => (cfg!.gestures.tuning.pinch_gap = v), "In palm lengths. Calibrate to fit your hand and camera.")}
        <div class="calib">
          {#if !calib}
            <button class="secondary" onclick={startCalibration} in:fade={{ duration: 150 }}>Calibrate pinch</button>
          {:else if calib.phase === "step"}
            {@const s = STEPS[calib.step]}
            <div class="card" transition:slide={{ duration: 200 }}>
              <div class="chead">
                <span class="dim">Step {calib.step + 1} of 2</span>
                <button class="ghost" onclick={stopCalibration}>Cancel</button>
              </div>
              {#key calib.step}
                <div in:fly={{ x: 16, duration: 200 }}>
                  <span class="name">{s.title}</span>
                  <span class="help">{s.help}</span>
                </div>
              {/key}
              <span class="track"><i style="width: {calib.progress * 100}%"></i></span>
              <span class="help">
                {#if !calib.seeing}Show your hand to the camera…{:else if calib.progress * (SETTLE_MS + COLLECT_MS) < SETTLE_MS}Get ready…{:else}Hold still…{/if}
                <span class="mono">gap {m ? m.pinch_gap.toFixed(2) : "—"}</span>
              </span>
            </div>
          {:else if calib.phase === "done"}
            <div class="card ok" transition:slide={{ duration: 200 }}>
              <span class="name">Pinch calibrated: {calib.threshold.toFixed(2)}</span>
              <span class="help">Touching measured {calib.touching.toFixed(2)}, apart {calib.apart.toFixed(2)} palm lengths. Saved.</span>
              <div class="chead"><button class="ghost" onclick={startCalibration}>Again</button><button class="ghost" onclick={stopCalibration}>Done</button></div>
            </div>
          {:else}
            <div class="card bad" transition:slide={{ duration: 200 }}>
              <span class="name">Calibration didn't work</span>
              <span class="help">{calib.reason}</span>
              <div class="chead"><button class="ghost" onclick={startCalibration}>Try again</button><button class="ghost" onclick={stopCalibration}>Close</button></div>
            </div>
          {/if}
        </div>
        {@render slider("Finger counts as straight above", t.extended_bend, 120, 175, 1, "°", (v) => (cfg!.gestures.tuning.extended_bend = Math.max(v, t.curled_bend + 10)))}
        {@render slider("Finger counts as curled below", t.curled_bend, 60, 150, 1, "°", (v) => (cfg!.gestures.tuning.curled_bend = Math.min(v, t.extended_bend - 10)), "The bars above show each finger's angle live.")}
      </section>

      <section>
        <h3>Dial</h3>
        {@render toggle("Pinch and hold opens the dial", cfg.gestures.dial, (v) => (cfg!.gestures.dial = v), "While control is on, pinch and hold, move towards a slice and let go to run it. Off, a pinch is an ordinary pose you can map.")}
      </section>

      <section>
        <h3>Cursor mode</h3>
        {@render slider("Cursor speed", mo!.cursor_speed, 0.3, 3, 0.05, "x", (v) => (cfg!.gestures.motion.cursor_speed = v), "The pointer follows the point where your fingertips meet; turn your wrist to move it. Slow moves stay precise; quicker ones go further.")}
        {@render toggle("Flick to jump across the screen", mo!.flick_jump, (v) => (cfg!.gestures.motion.flick_jump = v), "The screen is split into a 3×3 grid. A quick flick of your wrist jumps the pointer to the next square in that direction; then move slowly to aim.")}
        {@render slider("Pinch longer than this drags", mo!.drag_hold_ms, 150, 800, 25, " ms", (v) => (cfg!.gestures.motion.drag_hold_ms = v), "A quicker pinch clicks.")}
      </section>

      <section>
        <h3>Scrolling</h3>
        {@render slider("Scroll speed", mo!.scroll_speed, 0.3, 3, 0.05, "x", (v) => (cfg!.gestures.motion.scroll_speed = v))}
        {@render toggle("Reverse direction", mo!.scroll_reverse, (v) => (cfg!.gestures.motion.scroll_reverse = v), "Off: the page follows your hand, as if you were dragging it.")}
      </section>

      <section>
        <h3>Swipes</h3>
        {@render slider("Distance", mo!.swipe_distance, 0.6, 2.5, 0.05, "x", (v) => (cfg!.gestures.motion.swipe_distance = v), "In palm lengths. Shorter is more sensitive.")}
        {@render slider("Within", mo!.swipe_window_ms, 200, 700, 10, " ms", (v) => (cfg!.gestures.motion.swipe_window_ms = v), "Slower moves than this aren't swipes.")}
        {@render slider("Wait between swipes", mo!.swipe_cooldown_ms, 200, 2000, 50, " ms", (v) => (cfg!.gestures.motion.swipe_cooldown_ms = v), "Also stops your hand's way back from counting.")}
      </section>

      <section>
        <h3>On screen</h3>
        {@render toggle("Show the corner indicator", cfg.gestures.hud, (v) => (cfg!.gestures.hud = v), "A small pill in the top-right corner shows when control is on and names each gesture as it fires.")}
        <p class="help">Each gesture's own timing is in its editor: click it in the Gestures list.</p>
      </section>
    {/if}
  </div>
</aside>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 30;
    background: rgb(0 0 0 / 0.25);
  }
  .panel {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 31;
    width: min(380px, 100vw);
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    border-left: 1px solid var(--line);
    box-shadow: var(--shadow);
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 40px 16px 12px 20px;
    border-bottom: 1px solid var(--line);
  }
  h2 {
    margin: 0 auto 0 0;
    font: 600 16px/1.2 var(--display);
  }
  .saved {
    color: var(--accent);
    font-size: 12px;
    font-weight: 600;
  }
  .ghost,
  .icon {
    padding: 5px 10px;
    border-radius: 8px;
    color: var(--fg-2);
    font-size: 12px;
    font-weight: 550;
    transition:
      background 150ms var(--ease),
      transform 120ms var(--ease);
  }
  .icon {
    padding: 5px;
    display: grid;
  }
  .ghost:hover,
  .icon:hover {
    background: rgb(var(--ink) / 0.06);
  }
  .ghost:active,
  .icon:active {
    transform: scale(0.94);
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 8px 20px 24px;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px 0;
    border-bottom: 1px solid var(--line);
  }
  section:last-child {
    border-bottom: none;
  }
  h3 {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-3);
  }
  .name {
    color: var(--fg-1);
    font-size: 13px;
    font-weight: 550;
  }
  .help,
  .dim,
  .empty {
    color: var(--fg-3);
    font-size: 11.5px;
    line-height: 1.4;
  }
  .empty {
    margin: 0;
  }

  /* live reading */
  .live {
    position: sticky;
    top: -8px;
    z-index: 1;
    background: var(--bg-1);
  }
  .pose {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    font: 600 15px/1.2 var(--display);
  }
  .bends {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 6px;
  }
  .bend {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    font-size: 11px;
  }
  .bar {
    width: 10px;
    height: 40px;
    display: flex;
    align-items: flex-end;
    border-radius: 5px;
    background: rgb(var(--ink) / 0.06);
    overflow: hidden;
  }
  .bar i {
    width: 100%;
    border-radius: 5px;
    background: var(--fg-4);
    transition:
      height 120ms var(--ease),
      background 150ms var(--ease);
  }
  .bar i.extended {
    background: var(--accent);
  }
  .bar i.half {
    background: var(--warn);
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 12px;
    margin: 0;
    font-size: 12px;
  }
  dt {
    color: var(--fg-3);
  }
  dd {
    margin: 0;
    text-align: right;
    color: var(--fg-2);
    transition: color 150ms var(--ease);
  }
  dd.ok {
    color: var(--accent);
  }
  dd.off {
    color: var(--fg-3);
  }

  /* controls */
  .slider {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .row {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 12px;
  }
  .val {
    color: var(--fg-2);
    font-size: 12px;
  }
  input[type="range"] {
    appearance: none;
    width: 100%;
    height: 4px;
    margin: 6px 0;
    border-radius: 2px;
    background: linear-gradient(to right, var(--accent) var(--p), rgb(var(--ink) / 0.12) var(--p));
    cursor: pointer;
  }
  input[type="range"]::-webkit-slider-thumb {
    appearance: none;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.4);
    transition: transform 150ms var(--spring);
  }
  input[type="range"]:active::-webkit-slider-thumb {
    transform: scale(1.2);
  }
  .switch {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
    text-align: left;
  }
  .switch .text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    flex: 1;
  }
  .knob {
    flex: none;
    position: relative;
    width: 34px;
    height: 20px;
    border-radius: 10px;
    background: rgb(var(--ink) / 0.15);
    transition: background 180ms var(--ease);
  }
  .knob::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.3);
    transition: translate 220ms var(--spring);
  }
  .knob.on {
    background: var(--accent);
  }
  .knob.on::after {
    translate: 14px 0;
  }
  .calib {
    display: flex;
    flex-direction: column;
  }
  .secondary {
    align-self: flex-start;
    padding: 6px 12px;
    border-radius: 8px;
    background: rgb(var(--ink) / 0.08);
    color: var(--fg-1);
    font-size: 12px;
    font-weight: 600;
    transition: transform 120ms var(--ease);
  }
  .secondary:active {
    transform: scale(0.96);
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: 12px;
    background: rgb(var(--ink) / 0.04);
    border: 1px solid var(--line-2);
  }
  .card > div:not(.chead) {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .card.ok {
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .card.bad {
    border-color: color-mix(in srgb, var(--danger) 40%, transparent);
  }
  .chead {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .chead .ghost {
    padding: 3px 8px;
  }
  .track {
    height: 4px;
    border-radius: 2px;
    background: rgb(var(--ink) / 0.1);
    overflow: hidden;
  }
  .track i {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 60ms linear;
  }
  .help .mono {
    float: right;
  }
</style>
