<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { fade, fly, scale } from "svelte/transition";
  import type { Pairing } from "../lib/api";
  import Icon from "./Icon.svelte";

  let { pairing }: { pairing: Pairing } = $props();
  const digits = $derived(pairing.code.split(""));
</script>

<div class="scrim" transition:fade={{ duration: 180 }}>
  <div class="dialog" role="dialog" aria-label="Pair a phone" transition:scale={{ start: 0.95, duration: 220, easing: cubicOut }}>
    <span class="badge"><Icon name="link" size={20} /></span>
    <h3>Pair {pairing.device_name}</h3>
    <p>Type this code on your phone.</p>
    {#key pairing.code}
      <div class="code mono">
        {#each digits as d, i}
          <span in:fly={{ y: 10, duration: 220, delay: i * 35, easing: cubicOut }}>{d}</span>
        {/each}
      </div>
    {/key}
    {#if pairing.attempts_left < 5}
      <p class="warn" in:fade={{ duration: 150 }}>Wrong code. {pairing.attempts_left} tries left before a new code.</p>
    {:else}
      <p class="sub">You only do this once per phone.</p>
    {/if}
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: rgb(0 0 0 / 0.45);
    backdrop-filter: blur(6px);
  }
  .dialog {
    width: min(420px, calc(100vw - 32px));
    padding: 28px 28px 24px;
    border-radius: 18px;
    background: var(--bg-2);
    border: 1px solid var(--line-2);
    box-shadow: var(--shadow);
    text-align: center;
  }
  .badge {
    display: inline-grid;
    place-items: center;
    width: 44px;
    height: 44px;
    border-radius: 12px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h3 {
    margin: 14px 0 4px;
    font: 600 18px/1.3 var(--display);
  }
  p {
    margin: 0;
    color: var(--fg-3);
  }
  .code {
    display: flex;
    justify-content: center;
    gap: 8px;
    margin: 22px 0 18px;
  }
  .code span {
    display: grid;
    place-items: center;
    width: 46px;
    height: 58px;
    border-radius: 12px;
    background: var(--bg-3);
    border: 1px solid var(--line-2);
    font-size: 28px;
    font-weight: 600;
    color: var(--fg-1);
  }
  .code span:nth-child(3) {
    margin-right: 10px;
  }
  .warn {
    color: var(--warn);
  }
  .sub {
    font-size: 12px;
  }
</style>
