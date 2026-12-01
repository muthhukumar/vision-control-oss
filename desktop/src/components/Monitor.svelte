<script lang="ts">
  import { onMount } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { backOut } from "svelte/easing";
  import { gestureLabel, onFrame, onHand, type Control, type Fired, type Frame, type Hand, type Input } from "../lib/api";
  import Icon from "./Icon.svelte";

  let {
    input,
    error,
    mirror,
    feed,
    control,
    fired,
  }: {
    input: Input | undefined;
    error: string | null;
    mirror: boolean;
    /** Show the camera image; off shows only the hand skeleton. */
    feed: boolean;
    control: Control | null;
    fired: (Fired & { n: number }) | null;
  } = $props();

  // The toast shows each firing for about a second.
  let toast = $state<(Fired & { n: number }) | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (!fired) return;
    toast = fired;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = null), fired.error ? 2200 : 1000);
  });

  const R = 8; // progress ring radius
  const CIRC = 2 * Math.PI * R;
  const progress = $derived(control?.progress ?? 0);

  let canvas: HTMLCanvasElement;
  let overlay: HTMLCanvasElement;
  // The last hand seen stays drawn while the overlay fades out.
  let hand = $state<Hand | null>(null);
  let handVisible = $state(false);
  let drawQueued = false;
  let frameMirrored = $state(true);
  // The box takes the camera's shape (4:3 until the first frame says otherwise).
  let aspect = $state(4 / 3);
  let busy = false;

  const live = $derived(input?.status === "live" && !error);
  const showHand = $derived(live && handVisible);
  // A new input starts out with no hand until the tracker says otherwise.
  $effect(() => {
    if (!live) handVisible = false;
  });

  // MediaPipe's hand topology: thumb, four fingers, and the palm's knuckle line.
  const BONES: [number, number][] = [
    [0, 1], [1, 2], [2, 3], [3, 4],
    [0, 5], [5, 6], [6, 7], [7, 8],
    [9, 10], [10, 11], [11, 12],
    [13, 14], [14, 15], [15, 16],
    [0, 17], [17, 18], [18, 19], [19, 20],
    [5, 9], [9, 13], [13, 17],
  ];
  const TIPS = new Set([4, 8, 12, 16, 20]);

  function receiveHand(h: Hand) {
    handVisible = h.landmarks !== null;
    if (!h.landmarks) return; // keep the last pose for the fade-out
    hand = h;
    if (!drawQueued) {
      drawQueued = true;
      requestAnimationFrame(drawHand);
    }
  }

  // Drawn at the overlay's own pixel size (not the camera's), so lines stay crisp on big screens.
  function drawHand() {
    drawQueued = false;
    if (!overlay || !hand?.landmarks) return;
    const dpr = window.devicePixelRatio || 1;
    const w = Math.round(overlay.clientWidth * dpr);
    const h = Math.round(overlay.clientHeight * dpr);
    if (overlay.width !== w || overlay.height !== h) {
      overlay.width = w;
      overlay.height = h;
    }
    const g = overlay.getContext("2d")!;
    g.clearRect(0, 0, w, h);
    const pts = hand.landmarks.map(([x, y]) => [x * w, y * h]);
    const css = getComputedStyle(overlay);
    const accent = css.getPropertyValue("--accent").trim() || "#7ce0c3";
    const unit = Math.max(1, Math.min(w, h) / 480) * dpr * 0.75;

    g.lineCap = "round";
    g.lineJoin = "round";
    // A dark under-stroke keeps the bones readable over bright backgrounds.
    for (const [width, style] of [[5.5, "rgb(0 0 0 / 0.35)"], [2.5, accent]] as const) {
      g.lineWidth = width * unit;
      g.strokeStyle = style;
      g.beginPath();
      for (const [a, b] of BONES) {
        g.moveTo(pts[a][0], pts[a][1]);
        g.lineTo(pts[b][0], pts[b][1]);
      }
      g.stroke();
    }
    pts.forEach(([x, y], i) => {
      const r = (TIPS.has(i) ? 5 : 3.5) * unit;
      g.beginPath();
      g.arc(x, y, r, 0, Math.PI * 2);
      g.fillStyle = TIPS.has(i) ? accent : "#0f1113";
      g.fill();
      g.lineWidth = 1.75 * unit;
      g.strokeStyle = accent;
      g.stroke();
    });
  }

  // Decoding is async; while one frame decodes, newer ones are dropped rather than queued.
  async function draw(f: Frame) {
    if (busy || !canvas) return;
    busy = true;
    try {
      const bin = atob(f.jpeg);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      const bmp = await createImageBitmap(new Blob([bytes], { type: "image/jpeg" }));
      if (canvas.width !== bmp.width || canvas.height !== bmp.height) {
        canvas.width = bmp.width;
        canvas.height = bmp.height;
        aspect = bmp.width / bmp.height;
      }
      canvas.getContext("2d")!.drawImage(bmp, 0, 0);
      bmp.close();
      frameMirrored = f.mirrored;
    } catch {
      // A corrupt frame is skipped; the next one replaces it.
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    let off: (() => void) | undefined;
    let offHand: (() => void) | undefined;
    onFrame(draw).then((o) => (off = o));
    onHand(receiveHand).then((o) => (offHand = o));
    // Redraw at the new size when the window resizes.
    const ro = new ResizeObserver(() => requestAnimationFrame(drawHand));
    ro.observe(overlay);
    return () => {
      off?.();
      offHand?.();
      ro.disconnect();
    };
  });
</script>

<div class="monitor" class:engaged={live && control?.engaged} style="--ar: {aspect}">
  <span class="corner tl"></span><span class="corner tr"></span><span class="corner bl"></span><span class="corner br"></span>

  <canvas bind:this={canvas} width="640" height="480" class:show={live && feed} class:flip={mirror && frameMirrored}></canvas>
  <canvas bind:this={overlay} class="hand" class:show={showHand} class:flip={mirror && frameMirrored}></canvas>

  {#if live}
    <div class="chip" class:on={showHand} class:holding={showHand && progress > 0} transition:fade={{ duration: 180 }}>
      {#if showHand && progress > 0}
        <svg class="ring" width="20" height="20" viewBox="0 0 20 20" in:scale={{ start: 0.6, duration: 180 }}>
          <circle cx="10" cy="10" r={R} class="track" />
          <circle cx="10" cy="10" r={R} class="fill" stroke-dasharray={CIRC} stroke-dashoffset={CIRC * (1 - progress)} />
        </svg>
      {:else}
        <span class="dot"></span>
      {/if}
      {#key showHand}
        <span class="label" in:fade={{ duration: 180 }}>
          {showHand ? (hand?.handedness === "left" ? "Left hand" : hand?.handedness === "right" ? "Right hand" : "Hand") : "Show your hand"}
        </span>
      {/key}
      {#if showHand}
        {@const pose = control?.pose}
        {#key progress > 0 ? "hold" : pose}
          <span class="pose" in:fade={{ duration: 140 }}>
            {#if progress > 0}
              · Hold to {control?.engaged ? "stop" : "start"}
            {:else if pose}
              · {gestureLabel(pose)}
            {/if}
          </span>
        {/key}
        {#if hand?.fingers}
          <span class="fingers" title="Thumb to pinky: extended, half or curled" transition:fade={{ duration: 150 }}>
            {#each hand.fingers as f}
              <i class={f}></i>
            {/each}
          </span>
        {/if}
      {/if}
    </div>
  {/if}

  {#if live && toast}
    {#key toast.n}
      <div
        class="toast"
        class:bad={toast.error}
        in:scale={{ start: 0.85, duration: 240, easing: backOut }}
        out:fade={{ duration: 200 }}
      >
        <span class="g">{gestureLabel(toast.gesture)}</span>
        <span class="arrow">→</span>
        <b>{toast.action}</b>
        {#if toast.error}<span class="err">{toast.error}</span>{/if}
      </div>
    {/key}
  {/if}

  {#if !live}
    <div class="overlay" transition:fade={{ duration: 180 }}>
      {#if error}
        <div class="card error" in:scale={{ start: 0.96, duration: 220 }}>
          <Icon name="alert" size={22} />
          <strong>Can't use this camera</strong>
          <p>{error}</p>
        </div>
      {:else if !input}
        <div class="card" in:scale={{ start: 0.96, duration: 220 }}>
          <Icon name="camera" size={22} />
          <strong>Pick an input</strong>
          <p>Choose your phone or a camera on this computer.</p>
        </div>
      {:else if input.status === "offline"}
        <div class="card" in:scale={{ start: 0.96, duration: 220 }}>
          <Icon name="wifi" size={22} />
          <strong>{input.name} is offline</strong>
          <p>Open Mudra on the phone. It reconnects by itself when it's on the same Wi-Fi.</p>
        </div>
      {:else}
        <div class="card" in:scale={{ start: 0.96, duration: 220 }}>
          <span class="ring"></span>
          <strong>Waiting for the first frame</strong>
          <p>{input.kind === "phone" ? `Asking ${input.name} to start its camera…` : `Opening ${input.name}…`}</p>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .monitor {
    position: relative;
    width: min(100cqw, calc(100cqh * var(--ar)));
    aspect-ratio: var(--ar);
    transition: width 250ms var(--ease);
    border-radius: var(--radius);
    background:
      radial-gradient(circle at 50% 40%, rgb(var(--ink) / 0.03), transparent 70%),
      var(--bg-1);
    border: 1px solid var(--line);
    overflow: hidden;
    display: grid;
    place-items: center;
  }
  .monitor::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    pointer-events: none;
    z-index: 4;
    box-shadow: inset 0 0 0 2px var(--accent), inset 0 0 40px -10px var(--accent);
    opacity: 0;
    transition: opacity 260ms var(--ease);
  }
  .monitor.engaged::after {
    opacity: 1;
  }
  .ring {
    flex: none;
    margin: -4px -3px -4px -5px;
    rotate: -90deg;
  }
  .ring circle {
    fill: none;
    stroke-width: 2.5;
  }
  .ring .track {
    stroke: rgb(255 255 255 / 0.18);
  }
  .ring .fill {
    stroke: var(--accent);
    stroke-linecap: round;
    transition: stroke-dashoffset 120ms linear;
  }
  .pose {
    color: rgb(255 255 255 / 0.9);
    white-space: nowrap;
  }
  .pose:empty {
    display: none;
  }
  .fingers {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 12px;
    margin-left: 4px;
  }
  .fingers i {
    width: 3px;
    border-radius: 2px;
    background: rgb(255 255 255 / 0.55);
    transition:
      height 150ms var(--ease),
      background 150ms var(--ease);
  }
  .fingers i.extended {
    height: 12px;
    background: var(--accent);
  }
  .fingers i.half {
    height: 7px;
  }
  .fingers i.curled {
    height: 3px;
  }
  .toast {
    position: absolute;
    top: 16px;
    left: 50%;
    translate: -50% 0;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: calc(100% - 32px);
    padding: 8px 14px;
    border-radius: 12px;
    background: rgb(15 17 19 / 0.72);
    backdrop-filter: blur(12px);
    border: 1px solid color-mix(in srgb, var(--accent) 45%, transparent);
    color: rgb(255 255 255 / 0.75);
    font-size: 13px;
    white-space: nowrap;
  }
  .toast b {
    color: #fff;
    font-weight: 650;
  }
  .toast .arrow {
    color: var(--accent);
  }
  .toast.bad {
    border-color: color-mix(in srgb, var(--warn) 50%, transparent);
  }
  .toast .err {
    color: var(--warn);
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
    opacity: 0;
    transition:
      opacity 250ms var(--ease),
      transform 250ms var(--ease);
  }
  canvas.show {
    opacity: 1;
  }
  canvas.hand {
    pointer-events: none;
    transform-origin: center;
    scale: 0.985;
    transition:
      opacity 220ms var(--ease),
      scale 260ms var(--ease),
      transform 250ms var(--ease);
  }
  canvas.hand.show {
    scale: 1;
  }
  /* Tracking status, bottom-left inside the brackets. */
  .chip {
    position: absolute;
    left: 50%;
    translate: -50% 0;
    bottom: 16px;
    z-index: 3;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 12px 0 10px;
    border-radius: 999px;
    background: rgb(15 17 19 / 0.62);
    backdrop-filter: blur(10px);
    border: 1px solid rgb(255 255 255 / 0.08);
    color: rgb(255 255 255 / 0.72);
    font-size: 12px;
    transition:
      color 200ms var(--ease),
      border-color 200ms var(--ease);
  }
  .chip.on {
    color: #fff;
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .chip .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: rgb(255 255 255 / 0.35);
    transition:
      background 200ms var(--ease),
      box-shadow 200ms var(--ease),
      scale 260ms cubic-bezier(0.3, 1.6, 0.5, 1);
    scale: 0.8;
  }
  .chip.on .dot {
    background: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
    scale: 1;
  }
  .chip .label {
    display: inline-grid;
    white-space: nowrap;
  }
  canvas.flip {
    transform: scaleX(-1);
  }
  /* Viewfinder brackets. */
  .corner {
    position: absolute;
    width: 22px;
    height: 22px;
    border: 2px solid rgb(var(--ink) / 0.22);
    z-index: 2;
    pointer-events: none;
  }
  .tl {
    top: 14px;
    left: 14px;
    border-right: 0;
    border-bottom: 0;
    border-top-left-radius: 6px;
  }
  .tr {
    top: 14px;
    right: 14px;
    border-left: 0;
    border-bottom: 0;
    border-top-right-radius: 6px;
  }
  .bl {
    bottom: 14px;
    left: 14px;
    border-right: 0;
    border-top: 0;
    border-bottom-left-radius: 6px;
  }
  .br {
    bottom: 14px;
    right: 14px;
    border-left: 0;
    border-top: 0;
    border-bottom-right-radius: 6px;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 24px;
  }
  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    max-width: 360px;
    text-align: center;
    color: var(--fg-2);
  }
  .card strong {
    color: var(--fg-1);
    font: 600 16px/1.3 var(--display);
  }
  .card p {
    margin: 0;
    color: var(--fg-3);
  }
  .card.error {
    color: var(--danger);
    max-width: 440px;
  }
  .ring {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 2px solid rgb(var(--ink) / 0.12);
    border-top-color: var(--accent);
    animation: spin 800ms linear infinite;
  }
  @keyframes spin {
    to {
      rotate: 360deg;
    }
  }
</style>
