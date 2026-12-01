import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import Dial from "./components/Dial.svelte";
import Hud from "./components/Hud.svelte";

// The same page serves the main window and the two overlay windows (HUD and dial); in a browser,
// ?hud or ?dial previews them.
const label: string =
  "__TAURI_INTERNALS__" in window
    ? ((window as any).__TAURI_INTERNALS__.metadata?.currentWindow?.label ?? "main")
    : new URLSearchParams(location.search).has("hud")
      ? "hud"
      : new URLSearchParams(location.search).has("dial")
        ? "dial"
        : "main";
const overlay = label === "hud" || label === "dial";
if (overlay) document.documentElement.classList.add("overlay");

export default mount(label === "hud" ? Hud : label === "dial" ? Dial : App, { target: document.getElementById("app")! });
