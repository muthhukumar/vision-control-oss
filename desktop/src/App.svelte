<script lang="ts">
  import { onMount } from "svelte";
  import { fade, slide } from "svelte/transition";
  import InputRail from "./components/InputRail.svelte";
  import Monitor from "./components/Monitor.svelte";
  import PairingDialog from "./components/PairingDialog.svelte";
  import GesturePanel from "./components/GesturePanel.svelte";
  import TunePanel from "./components/TunePanel.svelte";
  import MappingEditor from "./components/MappingEditor.svelte";
  import DialPanel from "./components/DialPanel.svelte";
  import Icon from "./components/Icon.svelte";
  import {
    forgetPhone,
    getControl,
    getDial,
    getMappings,
    getState,
    onControl,
    onDial,
    onFired,
    onMappings,
    onState,
    onStats,
    refreshInputs,
    requestInputAccess,
    selectInput,
    setPaused,
    setPreview,
    type AppState,
    type Control,
    type DialView,
    type Fired,
    type MappingInfo,
    type Stats,
  } from "./lib/api";

  let app = $state<AppState | null>(null);
  let stats = $state<Stats>({ fps: 0, kbps: 0, latency_ms: null, rtt_ms: null, track_fps: 0, infer_ms: null });
  let mirror = $state(load("mirror", true));
  // Off by default: the preview shows only the tracked hand, not the camera image.
  let feed = $state(load("feed", false));
  let windowVisible = $state(!document.hidden);
  let control = $state<Control | null>(null);
  let mappings = $state<MappingInfo[]>([]);
  // The latest firing, numbered so the same action twice in a row still replays the toast.
  let fired = $state<(Fired & { n: number }) | null>(null);
  let flashes = $state<Record<string, number>>({});
  let firedCount = 0;
  let asking = $state(false);
  let tuning = $state(false);
  // The gesture being edited; "" adds a new one.
  let editing = $state<string | null>(null);
  // The dial slice being edited.
  let editingSlice = $state<number | null>(null);
  let dial = $state<DialView | null>(null);

  const mode = $derived(control?.paused ? "paused" : control?.engaged ? "active" : "standby");
  const modeLabel = $derived(
    mode === "paused" ? "Paused" : control?.cursor ? "Cursor" : control?.scrolling ? "Scrolling" : mode === "active" ? "Active" : "Standby",
  );

  function receiveFired(f: Fired) {
    firedCount += 1;
    fired = { ...f, n: firedCount };
    flashes = { ...flashes, [f.gesture]: firedCount };
  }
  async function askAccess() {
    asking = true;
    try {
      await requestInputAccess();
    } finally {
      // The prompt and the settings pane take a moment; the state arrives on its own.
      setTimeout(() => (asking = false), 1500);
    }
  }

  const current = $derived(app?.inputs.find((i) => i.id === app?.selected));
  const live = $derived(current?.status === "live" && !app?.error);

  function load<T>(key: string, fallback: T): T {
    try {
      const v = localStorage.getItem(`mudra.${key}`);
      return v === null ? fallback : JSON.parse(v);
    } catch {
      return fallback;
    }
  }
  function toggleFeed() {
    feed = !feed;
    try {
      localStorage.setItem("mudra.feed", JSON.stringify(feed));
    } catch {}
  }
  // Preview frames only while they're shown: saves the base64 + IPC work.
  $effect(() => {
    setPreview(feed && windowVisible);
  });
  function toggleMirror() {
    mirror = !mirror;
    try {
      localStorage.setItem("mudra.mirror", JSON.stringify(mirror));
    } catch {}
  }

  const ms = (v: number | null) => (v === null ? "—" : `${Math.round(v)}`);
  const mbps = (kbps: number) => (kbps / 1000).toFixed(1);

  onMount(() => {
    const offs: (() => void)[] = [];
    getState().then((s) => (app = s));
    getControl().then((c) => (control = c));
    getMappings().then((m) => (mappings = m));
    getDial().then((d) => (dial = d));
    onDial((d) => (dial = d)).then((o) => offs.push(o));
    onControl((c) => (control = c)).then((o) => offs.push(o));
    onFired(receiveFired).then((o) => offs.push(o));
    onMappings((m) => (mappings = m)).then((o) => offs.push(o));
    onState((s) => (app = s)).then((o) => offs.push(o));
    onStats((s) => (stats = s)).then((o) => offs.push(o));
    const vis = () => (windowVisible = !document.hidden);
    document.addEventListener("visibilitychange", vis);
    return () => {
      offs.forEach((o) => o());
      document.removeEventListener("visibilitychange", vis);
    };
  });
</script>

<div class="titlebar" data-tauri-drag-region></div>

{#if app}
  <div class="shell" in:fade={{ duration: 200 }}>
    <aside>
      <div class="brand" data-tauri-drag-region>
        <span class="mark"></span>
        <span class="word">Mudra</span>
      </div>
      <InputRail
        inputs={app.inputs}
        selected={app.selected}
        fps={stats.fps}
        onselect={selectInput}
        onforget={forgetPhone}
        onrefresh={refreshInputs}
      />
      {#if control && dial}
        <DialPanel {dial} {control} enabled={dial.enabled} onedit={(i) => (editingSlice = i)} />
      {/if}
      {#if control}
        <GesturePanel {control} {mappings} {flashes} onedit={(g) => (editing = g ?? "")} />
      {/if}
      <footer>
        <Icon name="wifi" size={14} />
        <span>
          Phones on the same Wi-Fi find <b>{app.desktop_name}</b> automatically.
          {#if app.addresses.length}
            Manual address: <span class="mono">{app.addresses[0]}:{app.port}</span>
          {/if}
        </span>
      </footer>
    </aside>

    <main>
      <header>
        <div class="title">
          <h1>{current?.name ?? "No input selected"}</h1>
          {#if current}
            <span class="pill" class:live>{live ? "Live" : current.status === "offline" ? "Offline" : "Standby"}</span>
          {/if}
        </div>
        <div class="tools">
          <div class="stats mono" class:dim={!live}>
            <span><b>{live ? stats.fps : "—"}</b> fps</span>
            <span><b>{live ? ms(stats.latency_ms) : "—"}</b> ms latency</span>
            <span title="Hand tracking time per frame ({stats.track_fps} of {stats.fps} frames tracked last second)">
              <b>{live ? ms(stats.infer_ms) : "—"}</b> ms inference
            </span>
            {#if current?.kind === "phone"}
              <span><b>{live ? ms(stats.rtt_ms) : "—"}</b> ms ping</span>
              <span><b>{live ? mbps(stats.kbps) : "—"}</b> Mb/s</span>
            {/if}
          </div>
          {#if control}
            <button
              class="mode {mode}"
              onclick={() => control && setPaused(!control.paused)}
              title={`${control.paused ? "Resume" : "Pause"} gestures${control.hotkey ? ` (${control.hotkey})` : ""}`}
            >
              <span class="lamp"></span>
              {#key modeLabel}
                <span in:fade={{ duration: 160 }}>{modeLabel}</span>
              {/key}
              {#if control.hotkey}<kbd>{control.hotkey}</kbd>{/if}
            </button>
          {/if}
          <button class="toggle" class:on={tuning} onclick={() => (tuning = !tuning)} title="Tune gesture recognition and timing">
            <Icon name="sliders" size={16} /> Tune
          </button>
          <button class="toggle" class:on={feed} onclick={toggleFeed} title="Show the camera image behind the hand">
            <Icon name="camera" size={16} /> Camera
          </button>
          <button class="toggle" class:on={mirror} onclick={toggleMirror} title="Mirror the preview">
            <Icon name="mirror" size={16} /> Mirror
          </button>
        </div>
      </header>
      {#if control && !control.input_allowed}
        <div class="banner" transition:slide={{ duration: 220 }}>
          <Icon name="key" size={18} />
          <span><b>Mudra can't press keys yet.</b> Gestures are recognized, but actions need Accessibility access (Privacy &amp; Security → Accessibility).</span>
          <button onclick={askAccess} disabled={asking}>{asking ? "Opening…" : "Allow access"}</button>
        </div>
      {/if}
      <section class="stage">
        <Monitor input={current} error={app.error} {mirror} {feed} {control} {fired} />
      </section>
    </main>
  </div>

  {#if tuning}
    <TunePanel onclose={() => (tuning = false)} onsaved={() => getMappings().then((m) => (mappings = m))} />
  {/if}

  {#if editing !== null}
    <MappingEditor
      gesture={editing || null}
      onclose={() => (editing = null)}
      onsaved={() => getMappings().then((m) => (mappings = m))}
    />
  {/if}

  {#if editingSlice !== null}
    <MappingEditor
      gesture={null}
      slice={editingSlice}
      onclose={() => (editingSlice = null)}
      onsaved={() => getDial().then((d) => (dial = d))}
    />
  {/if}

  {#if app.pairing}
    <PairingDialog pairing={app.pairing} />
  {/if}
{/if}

<style>
  .titlebar {
    position: fixed;
    inset: 0 0 auto 0;
    height: 36px;
    z-index: 10;
  }
  .shell {
    display: grid;
    grid-template-columns: 300px minmax(0, 1fr);
    height: 100%;
  }
  aside {
    display: flex;
    flex-direction: column;
    gap: 22px;
    padding: 46px 14px 16px;
    background: var(--bg-1);
    border-right: 1px solid var(--line);
    overflow-y: auto;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 6px;
  }
  .mark {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 5px solid var(--accent);
  }
  .word {
    font: 650 17px/1 var(--display);
    letter-spacing: -0.01em;
  }
  footer {
    margin-top: auto;
    display: flex;
    gap: 8px;
    padding: 12px;
    border-radius: 12px;
    background: rgb(var(--ink) / 0.03);
    color: var(--fg-3);
    font-size: 11.5px;
  }
  footer :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  footer b {
    color: var(--fg-2);
    font-weight: 600;
    word-break: break-all;
  }
  main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 40px 24px 24px;
    gap: 16px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
    width: 100%;
    max-width: 1600px;
    margin: 0 auto;
    position: relative;
    z-index: 11;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  h1 {
    margin: 0;
    font: 600 20px/1.2 var(--display);
    letter-spacing: -0.01em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pill {
    flex: none;
    padding: 3px 9px;
    border-radius: 99px;
    font-size: 11px;
    font-weight: 600;
    background: rgb(var(--ink) / 0.07);
    color: var(--fg-2);
    transition:
      background 200ms var(--ease),
      color 200ms var(--ease);
  }
  .pill.live {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .stats {
    display: flex;
    gap: 16px;
    color: var(--fg-3);
    font-size: 12px;
    transition: opacity 200ms var(--ease);
  }
  .stats b {
    color: var(--fg-1);
    font-weight: 600;
  }
  .stats.dim {
    opacity: 0.6;
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 11px;
    border-radius: 9px;
    border: 1px solid var(--line-2);
    color: var(--fg-2);
    font-size: 12px;
    font-weight: 550;
    transition:
      background 150ms var(--ease),
      color 150ms var(--ease),
      border-color 150ms var(--ease),
      transform 120ms var(--ease);
  }
  .toggle:active {
    transform: scale(0.96);
  }
  .toggle.on {
    background: var(--accent-soft);
    border-color: transparent;
    color: var(--accent);
  }
  .mode {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 7px 5px 11px;
    border-radius: 9px;
    border: 1px solid var(--line-2);
    color: var(--fg-2);
    font-size: 12px;
    font-weight: 600;
    transition:
      background 200ms var(--ease),
      color 200ms var(--ease),
      border-color 200ms var(--ease),
      transform 120ms var(--ease);
  }
  .mode:active {
    transform: scale(0.96);
  }
  .mode .lamp {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--fg-4);
    transition:
      background 200ms var(--ease),
      box-shadow 200ms var(--ease),
      scale 260ms var(--spring);
  }
  .mode.active {
    background: var(--accent-soft);
    border-color: transparent;
    color: var(--accent);
  }
  .mode.active .lamp {
    background: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
    scale: 1.15;
  }
  .mode.paused {
    color: var(--warn);
    border-color: color-mix(in srgb, var(--warn) 35%, transparent);
  }
  .mode.paused .lamp {
    background: var(--warn);
    border-radius: 2px;
    scale: 0.9;
  }
  kbd {
    padding: 1px 5px;
    border-radius: 5px;
    background: rgb(var(--ink) / 0.07);
    font: 600 10.5px/1.4 var(--mono, ui-monospace, monospace);
    color: var(--fg-3);
  }
  .banner {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    max-width: 1600px;
    margin: 0 auto;
    padding: 10px 10px 10px 14px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--warn) 10%, var(--bg-1));
    border: 1px solid color-mix(in srgb, var(--warn) 30%, transparent);
    color: var(--fg-2);
    font-size: 12.5px;
  }
  .banner :global(svg) {
    flex: none;
    color: var(--warn);
  }
  .banner b {
    color: var(--fg-1);
    font-weight: 600;
  }
  .banner button {
    flex: none;
    margin-left: auto;
    padding: 6px 12px;
    border-radius: 8px;
    background: var(--warn);
    color: #1d1606;
    font-size: 12px;
    font-weight: 650;
    transition:
      transform 120ms var(--ease),
      opacity 150ms var(--ease);
  }
  .banner button:active {
    transform: scale(0.96);
  }
  .banner button:disabled {
    opacity: 0.6;
  }
  .stage {
    flex: 1;
    min-height: 0;
    display: grid;
    place-items: center;
    container-type: size;
    width: 100%;
    max-width: 1600px;
    margin: 0 auto;
  }
</style>
