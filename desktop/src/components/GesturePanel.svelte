<script lang="ts">
  import { flip } from "svelte/animate";
  import { fade, fly } from "svelte/transition";
  import { gestureLabel, type Control, type MappingInfo } from "../lib/api";

  let {
    control,
    mappings,
    flashes,
    onedit,
  }: {
    control: Control;
    mappings: MappingInfo[];
    /** Bumped per gesture each time its mapping fires, to replay the row's flash. */
    flashes: Record<string, number>;
    /** Opens the editor for a mapping, or for a new one (null). */
    onedit: (gesture: string | null) => void;
  } = $props();

  const hint = $derived(
    control.paused
      ? `Paused. ${control.hotkey ? `Press ${control.hotkey} or click Paused` : "Click Paused"} to resume.`
      : control.cursor
        ? `Cursor mode: cup your hand as if holding a ball, fingertips towards the camera, and turn your wrist to move the pointer (it follows where your fingertips meet); flick the wrist to jump across the screen. Pinch to click, pinch and hold to drag, make a fist to hold the pointer still. Hold an open palm to leave.`
        : control.engaged
        ? `Hold a pose to fire it. Hold an open palm again, or drop your hand for a few seconds, to stop.`
        : `Hold an open palm for a second to start.${control.hotkey ? ` ${control.hotkey} pauses everything.` : ""}`,
  );
</script>

<section>
  <div class="head">
    <h2>Gestures</h2>
    <button class="add" onclick={() => onedit(null)} title="Map another gesture">+ Add</button>
  </div>
  {#key hint}
    <p class="hint" in:fade={{ duration: 180 }}>{hint}</p>
  {/key}
  <ul>
    {#each mappings as m (m.gesture)}
      <li animate:flip={{ duration: 220 }} in:fly={{ y: 6, duration: 200 }} out:fade={{ duration: 150 }}>
        <button
          class="row"
          class:held={control.engaged && !control.cursor && control.pose === m.gesture}
          class:soon={!m.ready}
          onclick={() => onedit(m.gesture)}
          title={m.problem ? `Not active: ${m.problem}` : "Edit"}
        >
        {#key flashes[m.gesture]}
          {#if flashes[m.gesture]}<span class="flash"></span>{/if}
        {/key}
        <span class="g">{gestureLabel(m.gesture)}</span>
        <span class="a">{m.action}</span>
        {#if !m.ready}
          <span class="tag warn">Check</span>
        {:else if m.continuous}
          <span class="tag" title="Works while you hold the pose">Held</span>
        {:else if m.trigger === "repeat"}
          <span class="tag" title="Repeats while you hold the pose">Repeat</span>
        {/if}
        </button>
      </li>
    {/each}
  </ul>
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
    justify-content: space-between;
  }
  .add {
    padding: 3px 8px;
    border-radius: 7px;
    color: var(--accent);
    font-size: 12px;
    font-weight: 600;
    transition:
      background 150ms var(--ease),
      transform 120ms var(--ease);
  }
  .add:hover {
    background: var(--accent-soft);
  }
  .add:active {
    transform: scale(0.94);
  }
  h2 {
    margin: 0 0 0 4px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-3);
  }
  .hint {
    margin: 0 4px 4px;
    color: var(--fg-3);
    font-size: 12px;
    line-height: 1.45;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .row {
    width: 100%;
    text-align: left;
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px 8px 12px;
    border-radius: 10px;
    font-size: 12.5px;
    overflow: hidden;
    transition:
      background 180ms var(--ease),
      opacity 180ms var(--ease),
      transform 120ms var(--ease);
  }
  .row:hover {
    background: rgb(var(--ink) / 0.04);
  }
  .row:active {
    transform: scale(0.98);
  }
  .row.held {
    background: var(--accent-soft);
  }
  .row.soon .g,
  .row.soon .a {
    opacity: 0.55;
  }
  .g {
    color: var(--fg-1);
    font-weight: 550;
    white-space: nowrap;
  }
  .a {
    margin-left: auto;
    color: var(--fg-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .row.held .a {
    color: var(--accent);
  }
  .tag {
    flex: none;
    padding: 1px 6px;
    border-radius: 6px;
    background: rgb(var(--ink) / 0.06);
    color: var(--fg-3);
    font-size: 10.5px;
    font-weight: 600;
  }
  .tag.warn {
    background: color-mix(in srgb, var(--warn) 18%, transparent);
    color: var(--warn);
  }
  /* Replays every time the mapping fires. */
  .flash {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--accent);
    opacity: 0;
    pointer-events: none;
    animation: flash 600ms var(--ease);
  }
  @keyframes flash {
    0% {
      opacity: 0.28;
    }
    100% {
      opacity: 0;
    }
  }
</style>
