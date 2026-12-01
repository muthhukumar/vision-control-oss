<script lang="ts">
  // Add or edit one gesture → action mapping. Reads like a sentence: "When I [gesture], [action]",
  // then how it fires. Saving applies at once (no restart). With `slice` set it edits a slice of
  // the dial instead: a name in place of the gesture, and it runs on letting go or while lit.
  import { onMount } from "svelte";
  import { fade, scale, slide } from "svelte/transition";
  import {
    POSES,
    SWIPES,
    gestureLabel,
    getGestureConfig,
    setGestureConfig,
    tryAction,
    type Action,
    type Dial,
    type GestureConfig,
    type Mapping,
    type Slice,
  } from "../lib/api";
  import Icon from "./Icon.svelte";

  let {
    gesture: editing,
    slice = null,
    onclose,
    onsaved,
  }: { gesture: string | null; slice?: number | null; onclose: () => void; onsaved: () => void } = $props();

  const DIRECTIONS = ["Up", "Up right", "Right", "Down right", "Down", "Down left", "Left", "Up left"];
  const onDial = $derived(slice !== null);
  let name = $state("");
  let sliceExists = $state(false);

  type Tab = "keys" | "media" | "mouse" | "open" | "shell" | "mode";
  const TABS: [Tab, string][] = [
    ["keys", "Shortcut"],
    ["media", "Media"],
    ["mouse", "Mouse"],
    ["open", "Open"],
    ["shell", "Command"],
    ["mode", "Mode"],
  ];
  const MEDIA: [string, string][] = [
    ["play_pause", "Play / pause"],
    ["next_track", "Next track"],
    ["prev_track", "Previous track"],
    ["volume_up", "Volume up"],
    ["volume_down", "Volume down"],
    ["mute", "Mute"],
  ];
  const MOUSE: [string, string][] = [
    ["click", "Click"],
    ["double_click", "Double-click"],
    ["right_click", "Right-click"],
    ["middle_click", "Middle-click"],
    ["scroll_up", "Scroll up"],
    ["scroll_down", "Scroll down"],
  ];

  let cfg = $state<GestureConfig | null>(null);
  let index = $state(-1);
  let gesture = $state("");
  let tab = $state<Tab>("keys");
  let keys = $state("");
  let media = $state("play_pause");
  let mouse = $state("click");
  let target = $state("");
  let command = $state("");
  let mode = $state<"cursor" | "scroll">("cursor");
  let trigger = $state<"once" | "repeat">("once");
  let delay = $state(0);
  let interval = $state(200);
  let cooldown = $state(800);
  let recording = $state(false);
  let confirmDelete = $state(false);
  let trying = $state(false);
  let tried = $state<{ ok: boolean; text: string } | null>(null);
  let saving = $state(false);

  const swipe = $derived(!onDial && gesture.startsWith("swipe_"));
  const poseHold = $derived(cfg?.gestures.pose_hold_ms ?? 300);
  const used = $derived(new Set((cfg?.mappings ?? []).filter((_, i) => i !== index).map((m) => m.gesture)));

  const action = $derived<Action>(
    tab === "keys"
      ? { type: "keys", keys: keys.trim() }
      : tab === "media"
        ? { type: "keys", keys: media }
        : tab === "mouse"
          ? { type: "mouse", mouse }
          : tab === "open"
            ? { type: "open", target: target.trim() }
            : tab === "shell"
              ? { type: "shell", command: command.trim() }
              : { type: "mode", mode },
  );
  const missing = $derived(
    !onDial && !gesture
      ? "Pick a gesture."
      : tab === "keys" && !keys.trim()
        ? "Record or type a shortcut."
        : tab === "open" && !target.trim()
          ? "Say what to open."
          : tab === "shell" && !command.trim()
            ? "Type a command."
            : swipe && action.type === "mode" && mode === "scroll"
              ? "Scrolling needs a pose you hold, not a swipe."
              : null,
  );
  const title = $derived(
    onDial ? `${DIRECTIONS[slice!]} slice` : index >= 0 ? "Edit gesture" : "Add gesture",
  );
  // What the slice shows when it isn't given a name.
  const actionName = $derived(
    tab === "media"
      ? (MEDIA.find(([k]) => k === media)?.[1] ?? "")
      : tab === "mouse"
        ? (MOUSE.find(([k]) => k === mouse)?.[1] ?? "")
        : tab === "mode"
          ? mode === "cursor" ? "Cursor mode" : "Scroll"
          : tab === "open"
            ? target.trim() ? `Open ${target.trim()}` : "Name (optional)"
            : "Name (optional)",
  );
  // Modes and swipes have no repeat; scroll works for as long as the pose is held.
  const canRepeat = $derived(!swipe && action.type !== "mode");

  function load(m: Mapping | Slice) {
    if ("gesture" in m) {
      gesture = m.gesture;
      cooldown = m.cooldown_ms;
    } else {
      name = m.label ?? "";
    }
    trigger = m.trigger;
    delay = m.delay_ms;
    interval = m.interval_ms;
    const a = m.action;
    if (a.type === "keys" && MEDIA.some(([k]) => k === a.keys)) [tab, media] = ["media", a.keys];
    else if (a.type === "keys") [tab, keys] = ["keys", a.keys];
    else if (a.type === "mouse") [tab, mouse] = ["mouse", a.mouse];
    else if (a.type === "open") [tab, target] = ["open", a.target];
    else if (a.type === "shell") [tab, command] = ["shell", a.command];
    else [tab, mode] = ["mode", a.mode === "scroll" ? "scroll" : "cursor"];
  }

  onMount(() => {
    getGestureConfig().then((c) => {
      cfg = c;
      if (onDial) {
        const s = c.dials[0]?.slices[slice!];
        sliceExists = !!s;
        if (s) load(s);
        else delay = 400;
        return;
      }
      index = editing === null ? -1 : c.mappings.findIndex((m) => m.gesture === editing);
      if (index >= 0) load(c.mappings[index]);
      else {
        const engage = c.gestures.engage_pose;
        gesture = [...POSES, ...SWIPES].find((g) => g !== engage && !c.mappings.some((m) => m.gesture === g)) ?? "";
      }
    });
    window.addEventListener("keydown", onkey, true);
    return () => window.removeEventListener("keydown", onkey, true);
  });

  // ---- shortcut recording ----
  const CODES: Record<string, string> = {
    Space: "space", Enter: "enter", Tab: "tab", Escape: "esc", Backspace: "backspace", Delete: "delete",
    Home: "home", End: "end", PageUp: "pageup", PageDown: "pagedown",
    ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down",
    Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Semicolon: ";", Quote: "'",
    Comma: ",", Period: ".", Slash: "/", Backslash: "\\", Backquote: "`",
  };
  function keyName(code: string): string | null {
    if (code.startsWith("Key")) return code.slice(3).toLowerCase();
    if (code.startsWith("Digit")) return code.slice(5);
    if (/^F([1-9]|1[0-2])$/.test(code)) return code.toLowerCase();
    return CODES[code] ?? null;
  }
  function onkey(e: KeyboardEvent) {
    if (recording) {
      e.preventDefault();
      e.stopPropagation();
      const k = keyName(e.code);
      if (!k) return; // a modifier on its own: wait for the key
      const mods = [e.ctrlKey && "ctrl", e.altKey && "alt", e.shiftKey && "shift", e.metaKey && "cmd"].filter(Boolean);
      keys = [...mods, k].join("+");
      recording = false;
      return;
    }
    if (e.key === "Escape") {
      e.stopPropagation();
      onclose();
    }
  }
  const SYMBOLS: Record<string, string> = {
    ctrl: "⌃", control: "⌃", alt: "⌥", option: "⌥", opt: "⌥", shift: "⇧", cmd: "⌘", command: "⌘", super: "⌘", meta: "⌘",
    left: "←", right: "→", up: "↑", down: "↓", enter: "↩", return: "↩", tab: "⇥", esc: "⎋", escape: "⎋",
    backspace: "⌫", delete: "⌦", space: "Space",
  };
  const pretty = (combo: string) =>
    combo
      .split("+")
      .map((p) => p.trim().toLowerCase())
      .filter(Boolean)
      .map((p) => SYMBOLS[p] ?? p.toUpperCase());

  async function tryIt() {
    trying = true;
    tried = null;
    try {
      await tryAction($state.snapshot(action) as Action);
      tried = { ok: true, text: "It worked." };
    } catch (e) {
      tried = { ok: false, text: String(e) };
    } finally {
      trying = false;
    }
  }

  async function write(mappings: Mapping[], dials?: Dial[]) {
    if (!cfg) return;
    saving = true;
    try {
      await setGestureConfig($state.snapshot(cfg.gestures), mappings, dials);
      onsaved();
      onclose();
    } finally {
      saving = false;
    }
  }

  /** Sets this slice of the first dial (null empties it). */
  function writeSlice(s: Slice | null) {
    if (!cfg) return;
    const dials = $state.snapshot(cfg.dials) as Dial[];
    if (!dials.length) dials.push({ name: "Main", slices: Array(8).fill(null) });
    dials[0].slices[slice!] = s;
    write($state.snapshot(cfg.mappings) as Mapping[], dials);
  }

  function save() {
    if (!cfg || missing) return;
    if (onDial) {
      writeSlice({
        label: name.trim() || null,
        action: $state.snapshot(action) as Action,
        trigger: canRepeat ? trigger : "once",
        interval_ms: interval,
        delay_ms: delay,
      });
      return;
    }
    const m: Mapping = {
      gesture,
      action: $state.snapshot(action) as Action,
      trigger: canRepeat ? trigger : "once",
      interval_ms: interval,
      cooldown_ms: cooldown,
      delay_ms: swipe ? 0 : delay,
    };
    const mappings = $state.snapshot(cfg.mappings) as Mapping[];
    if (index >= 0) mappings[index] = m;
    else mappings.push(m);
    write(mappings);
  }

  function remove() {
    if (!cfg || (index < 0 && !sliceExists)) return;
    if (!confirmDelete) {
      confirmDelete = true;
      return;
    }
    if (onDial) return writeSlice(null);
    write(($state.snapshot(cfg.mappings) as Mapping[]).filter((_, i) => i !== index));
  }
</script>

{#snippet slider(label: string, value: number, min: number, max: number, step: number, set: (v: number) => void, help?: string)}
  <label class="slider">
    <span class="row"><span>{label}</span><span class="mono val">{Math.round(value)} ms</span></span>
    <input
      type="range"
      {min}
      {max}
      {step}
      {value}
      style="--p: {((value - min) / (max - min)) * 100}%"
      oninput={(e) => set(Number((e.currentTarget as HTMLInputElement).value))}
    />
    {#if help}<span class="help">{help}</span>{/if}
  </label>
{/snippet}

<div class="scrim" onclick={onclose} transition:fade={{ duration: 180 }} role="presentation"></div>
<div class="sheet" role="dialog" aria-label={title} transition:scale={{ start: 0.96, duration: 220, opacity: 0 }}>
  <header>
    <h2>{title}</h2>
    <button class="icon" onclick={onclose} title="Close (Esc)"><Icon name="close" size={16} /></button>
  </header>

  {#if cfg}
    <div class="body" in:fade={{ duration: 160 }}>
      {#if onDial}
      <div class="sentence">
        <span class="word">Called</span>
        <input class="text name" bind:value={name} placeholder={actionName} spellcheck="false" aria-label="Name on the dial" />
      </div>
      {:else}
      <div class="sentence">
        <span class="word">When I</span>
        <select bind:value={gesture} aria-label="Gesture">
          <optgroup label="Poses">
            {#each POSES as p}
              <option value={p} disabled={p === cfg.gestures.engage_pose || used.has(p)}>
                {gestureLabel(p)}{p === cfg.gestures.engage_pose ? " (turns control on/off)" : used.has(p) ? " (in use)" : ""}
              </option>
            {/each}
          </optgroup>
          <optgroup label="Swipes">
            {#each SWIPES as p}
              <option value={p} disabled={used.has(p)}>{gestureLabel(p)}{used.has(p) ? " (in use)" : ""}</option>
            {/each}
          </optgroup>
        </select>
      </div>
      {/if}

      <div class="tabs" role="tablist">
        {#each TABS as [id, name]}
          <button role="tab" aria-selected={tab === id} class:on={tab === id} onclick={() => ((tab = id), (tried = null))}>{name}</button>
        {/each}
      </div>

      <div class="field">
        {#key tab}
          <div in:fade={{ duration: 150 }}>
            {#if tab === "keys"}
              <div class="recorder" class:recording>
                <div class="combo">
                  {#if recording}
                    <span class="placeholder">Press the shortcut…</span>
                  {:else if keys.trim()}
                    {#each pretty(keys) as k}<kbd>{k}</kbd>{/each}
                  {:else}
                    <span class="placeholder">No shortcut yet</span>
                  {/if}
                </div>
                <button class="secondary" onclick={() => (recording = !recording)}>{recording ? "Cancel" : "Record"}</button>
              </div>
              <input class="text mono" bind:value={keys} placeholder="or type it: cmd+shift+4" spellcheck="false" />
              <span class="help">Some system shortcuts (like ⌘Tab) can't be recorded here; type them instead.</span>
            {:else if tab === "media"}
              <div class="choices">
                {#each MEDIA as [id, name]}
                  <button class:on={media === id} onclick={() => (media = id)}>{name}</button>
                {/each}
              </div>
            {:else if tab === "mouse"}
              <div class="choices">
                {#each MOUSE as [id, name]}
                  <button class:on={mouse === id} onclick={() => (mouse = id)}>{name}</button>
                {/each}
              </div>
              <span class="help">Acts where the pointer is now.</span>
            {:else if tab === "open"}
              <input class="text" bind:value={target} placeholder="Safari, ~/Documents/notes.md or https://…" spellcheck="false" />
              <span class="help">An app's name, a file or folder, or a web address.</span>
            {:else if tab === "shell"}
              <textarea class="text mono" rows="3" bind:value={command} placeholder="say hello" spellcheck="false"></textarea>
              <span class="help">Runs with <span class="mono">sh -c</span> in your home folder.</span>
            {:else}
              <div class="choices two">
                <button class:on={mode === "cursor"} onclick={() => (mode = "cursor")}>
                  <b>Cursor mode</b><span>Hold your hand as if round a ball and turn your wrist to move the pointer; a flick jumps across the screen. Pinch to click, pinch and hold to drag, fist to hold still. Open palm to leave.</span>
                </button>
                <button class:on={mode === "scroll"} disabled={swipe} onclick={() => (mode = "scroll")}>
                  {#if onDial}
                    <b>Scroll mode</b><span>Pinch and move your hand up or down to drag the page; let go to move back for more. Open palm to leave.</span>
                  {:else}
                    <b>Scroll while held</b><span>Move your hand up or down to scroll, for as long as you hold the pose.</span>
                  {/if}
                </button>
              </div>
            {/if}
          </div>
        {/key}
      </div>

      {#if tab === "open" || tab === "shell"}
        <div class="try" transition:slide={{ duration: 180 }}>
          <button class="secondary" onclick={tryIt} disabled={trying || !!missing}>{trying ? "Running…" : "Try it"}</button>
          {#if tried}<span class:ok={tried.ok} class:bad={!tried.ok} in:fade={{ duration: 150 }}>{tried.text}</span>{/if}
        </div>
      {/if}

      {#if onDial}
        {#if canRepeat}
          <div class="timing" transition:slide={{ duration: 200 }}>
            <div class="seg" role="radiogroup">
              {#each ["once", "repeat"] as const as tr}
                <button class:on={trigger === tr} role="radio" aria-checked={trigger === tr} onclick={() => (trigger = tr)}>
                  {tr === "once" ? "When I let go" : "Repeat while lit"}
                </button>
              {/each}
            </div>
            {#if trigger === "repeat"}
              <div transition:slide={{ duration: 180 }}>
                {@render slider("Lit this long before it starts", delay, 0, 1500, 50, (v) => (delay = v))}
                {@render slider("Repeat every", interval, 50, 1000, 10, (v) => (interval = v))}
              </div>
            {/if}
          </div>
        {/if}
      {:else if !swipe}
        <div class="timing" transition:slide={{ duration: 200 }}>
          {#if canRepeat}
            <div class="seg" role="radiogroup">
              {#each ["once", "repeat"] as const as tr}
                <button class:on={trigger === tr} role="radio" aria-checked={trigger === tr} onclick={() => (trigger = tr)}>
                  {tr === "once" ? "Once per hold" : "Repeat while held"}
                </button>
              {/each}
            </div>
          {/if}
          {@render slider(action.type === "mode" && mode === "scroll" ? "Hold before scrolling starts" : "Hold before it fires", Math.max(delay, poseHold), poseHold, 2000, 50, (v) => (delay = v))}
          {#if canRepeat && trigger === "repeat"}
            {@render slider("Repeat every", interval, 50, 1000, 10, (v) => (interval = v))}
          {:else if action.type !== "mode"}
            {@render slider("Wait before it can fire again", cooldown, 0, 3000, 50, (v) => (cooldown = v))}
          {/if}
        </div>
      {:else}
        <p class="help" transition:slide={{ duration: 200 }}>Swipe distance and speed are under Tune → Swipes.</p>
      {/if}
    </div>

    <footer>
      {#if index >= 0 || sliceExists}
        <button class="danger" class:confirm={confirmDelete} onclick={remove} disabled={saving}>{confirmDelete ? (onDial ? "Empty it?" : "Delete it?") : onDial ? "Empty slice" : "Delete"}</button>
      {/if}
      <span class="missing">
        {#if missing}<span in:fade={{ duration: 150 }}>{missing}</span>{/if}
      </span>
      <button class="ghost" onclick={onclose}>Cancel</button>
      <button class="primary" onclick={save} disabled={!!missing || saving}>{saving ? "Saving…" : "Save"}</button>
    </footer>
  {/if}
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 40;
    background: rgb(0 0 0 / 0.35);
  }
  .sheet {
    position: fixed;
    z-index: 41;
    top: 50%;
    left: 50%;
    translate: -50% -50%;
    width: min(520px, calc(100vw - 32px));
    max-height: calc(100vh - 80px);
    display: flex;
    flex-direction: column;
    border-radius: 16px;
    background: var(--bg-1);
    border: 1px solid var(--line-2);
    box-shadow: var(--shadow);
  }
  header {
    display: flex;
    align-items: center;
    padding: 16px 14px 8px 20px;
  }
  h2 {
    margin: 0 auto 0 0;
    font: 600 16px/1.2 var(--display);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 8px 20px 18px;
    overflow-y: auto;
  }
  .sentence {
    display: flex;
    align-items: center;
    gap: 10px;
    font: 600 18px/1.2 var(--display);
  }
  .word {
    color: var(--fg-3);
  }
  .text.name {
    flex: 1;
    min-width: 0;
    font: inherit;
  }
  select {
    flex: 1;
    min-width: 0;
    padding: 7px 10px;
    border-radius: 10px;
    border: 1px solid var(--line-2);
    background: var(--bg-2);
    color: var(--fg-1);
    font: inherit;
  }
  .tabs {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    padding: 3px;
    border-radius: 10px;
    background: rgb(var(--ink) / 0.06);
  }
  .tabs button,
  .seg button {
    padding: 6px 4px;
    border-radius: 7px;
    color: var(--fg-3);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    transition:
      background 180ms var(--ease),
      color 180ms var(--ease);
  }
  .tabs button.on,
  .seg button.on {
    background: var(--bg-3);
    color: var(--fg-1);
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.2);
  }
  .field > div {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 92px;
  }
  .recorder {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 8px 8px 12px;
    border-radius: 12px;
    border: 1px solid var(--line-2);
    background: var(--bg-2);
    transition:
      border-color 180ms var(--ease),
      box-shadow 180ms var(--ease);
  }
  .recorder.recording {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .combo {
    flex: 1;
    display: flex;
    gap: 5px;
    min-height: 28px;
    align-items: center;
  }
  kbd {
    min-width: 26px;
    padding: 4px 7px;
    border-radius: 7px;
    background: rgb(var(--ink) / 0.08);
    border-bottom: 2px solid rgb(var(--ink) / 0.12);
    text-align: center;
    font: 600 13px/1.2 var(--font);
    animation: pop 200ms var(--spring);
  }
  @keyframes pop {
    from {
      scale: 0.7;
      opacity: 0;
    }
  }
  .placeholder {
    color: var(--fg-3);
  }
  .recording .placeholder {
    color: var(--accent);
  }
  .text {
    width: 100%;
    padding: 9px 12px;
    border-radius: 10px;
    border: 1px solid var(--line-2);
    background: var(--bg-2);
    color: var(--fg-1);
    font-size: 13px;
    resize: vertical;
    user-select: text;
    -webkit-user-select: text;
    transition: border-color 150ms var(--ease);
  }
  .text:focus {
    outline: none;
    border-color: var(--accent);
  }
  .choices {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }
  .choices.two {
    grid-template-columns: 1fr 1fr;
  }
  .choices button {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 9px 10px;
    border-radius: 10px;
    border: 1px solid var(--line-2);
    color: var(--fg-2);
    font-size: 12.5px;
    font-weight: 550;
    text-align: left;
    transition:
      background 160ms var(--ease),
      border-color 160ms var(--ease),
      color 160ms var(--ease),
      transform 120ms var(--ease);
  }
  .choices button:active {
    transform: scale(0.97);
  }
  .choices button.on {
    background: var(--accent-soft);
    border-color: transparent;
    color: var(--accent);
  }
  .choices button:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .choices b {
    font-weight: 600;
    color: var(--fg-1);
  }
  .choices button.on b {
    color: var(--accent);
  }
  .choices span {
    font-size: 11.5px;
    font-weight: 400;
    line-height: 1.4;
    color: var(--fg-3);
  }
  .help {
    margin: 0;
    color: var(--fg-3);
    font-size: 11.5px;
    line-height: 1.4;
  }
  .try {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 12px;
  }
  .ok {
    color: var(--accent);
  }
  .bad {
    color: var(--danger);
  }
  .timing {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px;
    border-radius: 12px;
    background: rgb(var(--ink) / 0.03);
  }
  .seg {
    display: grid;
    grid-template-columns: 1fr 1fr;
    padding: 2px;
    border-radius: 8px;
    background: rgb(var(--ink) / 0.07);
  }
  .slider {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
  }
  .row {
    display: flex;
    justify-content: space-between;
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
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 16px;
    border-top: 1px solid var(--line);
  }
  .missing {
    flex: 1;
    color: var(--fg-3);
    font-size: 12px;
    text-align: right;
  }
  .primary,
  .secondary,
  .ghost,
  .danger,
  .icon {
    padding: 7px 14px;
    border-radius: 9px;
    font-size: 12.5px;
    font-weight: 600;
    transition:
      background 150ms var(--ease),
      color 150ms var(--ease),
      opacity 150ms var(--ease),
      transform 120ms var(--ease);
  }
  .primary {
    background: var(--accent);
    color: var(--accent-ink);
  }
  .secondary {
    flex: none;
    background: rgb(var(--ink) / 0.08);
    color: var(--fg-1);
  }
  .ghost {
    color: var(--fg-2);
  }
  .ghost:hover,
  .icon:hover {
    background: rgb(var(--ink) / 0.06);
  }
  .icon {
    padding: 5px;
    display: grid;
    color: var(--fg-2);
  }
  .danger {
    color: var(--danger);
  }
  .danger.confirm {
    background: var(--danger);
    color: #fff;
  }
  button:active:not(:disabled) {
    transform: scale(0.96);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
