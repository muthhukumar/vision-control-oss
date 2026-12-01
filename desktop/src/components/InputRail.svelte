<script lang="ts">
  import { flip } from "svelte/animate";
  import { fade, fly } from "svelte/transition";
  import type { Input } from "../lib/api";
  import Icon from "./Icon.svelte";

  let {
    inputs,
    selected,
    fps,
    onselect,
    onforget,
    onrefresh,
  }: {
    inputs: Input[];
    selected: string | null;
    fps: number;
    onselect: (id: string) => void;
    onforget: (deviceId: string) => void;
    onrefresh: () => Promise<void>;
  } = $props();

  let refreshing = $state(false);

  const phones = $derived(inputs.filter((i) => i.kind === "phone"));
  const locals = $derived(inputs.filter((i) => i.kind === "local"));

  const label = (i: Input) =>
    ({
      live: `Live · ${fps} fps`,
      starting: "Starting…",
      connected: "Connected · standby",
      offline: "Offline",
      available: "Ready",
    })[i.status];

  async function refresh() {
    refreshing = true;
    try {
      await onrefresh();
    } finally {
      refreshing = false;
    }
  }
</script>

{#snippet channel(i: Input)}
    <button
      class="channel"
      class:selected={selected === i.id}
      class:offline={i.status === "offline"}
      onclick={() => onselect(i.id)}
      title={i.name}
    >
      <span class="glyph"><Icon name={i.kind === "phone" ? "phone" : "camera"} /></span>
      <span class="text">
        <span class="name">{i.name}</span>
        <span class="status mono">{label(i)}</span>
      </span>
      <span class="tally {i.status}" class:on={selected === i.id}></span>
    </button>
    {#if i.kind === "phone"}
      <button class="forget" title="Forget this phone" onclick={() => onforget(i.id.slice("phone:".length))}>
        <Icon name="close" size={14} />
      </button>
    {/if}
{/snippet}

<nav class="rail">
  <section>
    <h2>Phones</h2>
    {#each phones as i (i.id)}
      <div class="row" animate:flip={{ duration: 220 }} in:fly={{ y: 6, duration: 200 }} out:fade={{ duration: 150 }}>{@render channel(i)}</div>
    {:else}
      <p class="hint" in:fade={{ duration: 200 }}>No phone paired yet. Open Mudra on your phone; it finds this computer by itself.</p>
    {/each}
  </section>

  <section>
    <div class="head">
      <h2>This computer</h2>
      <button class="icon-btn" class:spin={refreshing} onclick={refresh} title="Look for cameras again" disabled={refreshing}>
        <Icon name="refresh" size={15} />
      </button>
    </div>
    {#each locals as i (i.id)}
      <div class="row" animate:flip={{ duration: 220 }} in:fly={{ y: 6, duration: 200 }} out:fade={{ duration: 150 }}>{@render channel(i)}</div>
    {:else}
      <p class="hint" in:fade={{ duration: 200 }}>No camera found. A closed laptop's camera is switched off; plug in a webcam or use your phone.</p>
    {/each}
  </section>
</nav>

<style>
  .rail {
    display: flex;
    flex-direction: column;
    gap: 22px;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    margin: 0 0 4px 4px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-3);
  }
  .head h2 {
    margin-bottom: 0;
  }
  .hint {
    margin: 0;
    padding: 12px 14px;
    border: 1px dashed var(--line-2);
    border-radius: 12px;
    color: var(--fg-3);
    font-size: 12px;
  }
  .row {
    position: relative;
  }
  .channel {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 11px 14px 11px 12px;
    border-radius: 12px;
    border: 1px solid transparent;
    text-align: left;
    transition:
      background 180ms var(--ease),
      border-color 180ms var(--ease),
      transform 120ms var(--ease);
  }
  .channel:hover {
    background: rgb(var(--ink) / 0.04);
  }
  .channel:active {
    transform: scale(0.98);
  }
  .channel.selected {
    background: var(--bg-3);
    border-color: var(--line-2);
  }
  .channel.offline .name,
  .channel.offline .glyph {
    opacity: 0.55;
  }
  .glyph {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    flex: none;
    border-radius: 10px;
    background: rgb(var(--ink) / 0.05);
    color: var(--fg-2);
    transition:
      background 180ms var(--ease),
      color 180ms var(--ease);
  }
  .selected .glyph {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }
  .name {
    font-weight: 550;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .status {
    font-size: 11px;
    color: var(--fg-3);
  }
  /* Tally light, like a broadcast switcher: lit = on air. */
  .tally {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--fg-4);
    transition:
      background 220ms var(--ease),
      box-shadow 220ms var(--ease),
      transform 220ms var(--spring);
  }
  .tally.connected,
  .tally.available {
    background: rgb(var(--ink) / 0.28);
  }
  .tally.starting {
    background: var(--warn);
  }
  .tally.live {
    background: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft), 0 0 12px var(--accent);
  }
  .tally.on {
    transform: scale(1.15);
  }
  .tally.offline {
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--fg-4);
  }
  .forget {
    position: absolute;
    right: 30px;
    top: 50%;
    translate: 0 -50%;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 7px;
    color: var(--fg-3);
    opacity: 0;
    transition:
      opacity 150ms var(--ease),
      background 150ms var(--ease);
  }
  .row:hover .forget,
  .forget:focus-visible {
    opacity: 1;
  }
  .forget:hover {
    background: rgb(var(--ink) / 0.08);
    color: var(--danger);
  }
  .icon-btn {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 8px;
    color: var(--fg-3);
    transition:
      background 150ms var(--ease),
      color 150ms var(--ease);
  }
  .icon-btn:hover {
    background: rgb(var(--ink) / 0.06);
    color: var(--fg-1);
  }
  .icon-btn.spin :global(svg) {
    animation: spin 700ms linear infinite;
  }
  @keyframes spin {
    to {
      rotate: 360deg;
    }
  }
</style>
