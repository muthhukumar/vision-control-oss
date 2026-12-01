// Dev-only stand-in for the Rust backend. Open http://localhost:1431/?scene=<name> to land in a
// state: live (default), pairing, empty, starting, error, offline, many, paused, noaccess, cursor
// (control in cursor mode), custom (extra mappings, one broken). Add &hud to preview the HUD window. In
// "live" a fake hand follows the blob on a 6 s script: open palm (control turns on), fist
// (play/pause fires), thumbs up (volume repeats), then out of view.
import type { Action, AppState, Control, Dial, DialView, Fired, FingerState, Frame, GestureConfig, GestureSettings, Hand, Input, Mapping, MappingInfo, PoseId, Stats } from "./api";

const scene = new URLSearchParams(location.search).get("scene") ?? "live";

const phone = (id: string, name: string, status: Input["status"]): Input => ({ id: `phone:${id}`, name, kind: "phone", status });
const cam = (i: number, name: string, status: Input["status"] = "available"): Input => ({ id: `local:${i}`, name, kind: "local", status });

let state: AppState = {
  desktop_name: "Muthus-MacBook-Pro",
  addresses: ["192.168.1.42"],
  port: 47821,
  inputs: [phone("p1", "Pixel 8 Pro", "live"), cam(0, "MacBook Pro Camera")],
  selected: "phone:p1",
  pairing: null,
  error: null,
};

if (scene === "pairing") state.pairing = { code: "482915", device_name: "Galaxy S24", attempts_left: 5 };
if (scene === "empty") state = { ...state, inputs: [], selected: null };
if (scene === "starting") state.inputs[0].status = "starting";
if (scene === "offline") state = { ...state, inputs: [phone("p1", "Pixel 8 Pro", "offline"), cam(0, "MacBook Pro Camera")], selected: "phone:p1" };
if (scene === "error") {
  state = { ...state, inputs: [phone("p1", "Pixel 8 Pro", "connected"), cam(0, "MacBook Pro Camera", "starting")], selected: "local:0" };
  state.error = "MacBook Pro Camera: camera access was not granted (System Settings → Privacy & Security → Camera)";
}
if (scene === "many")
  state.inputs = [
    phone("p1", "Pixel 8 Pro", "live"),
    phone("p2", "Galaxy S24 Ultra (work phone with a long name)", "connected"),
    phone("p3", "OnePlus 12", "offline"),
    cam(0, "MacBook Pro Camera"),
    cam(1, "Logitech BRIO 4K Stream Edition"),
  ];

const stateSubs = new Set<(s: AppState) => void>();
const push = () => stateSubs.forEach((cb) => cb(structuredClone(state)));

export const getState = async () => structuredClone(state);

export const selectInput = async (id: string) => {
  state.inputs = state.inputs.map((i) => ({
    ...i,
    status: i.id === id ? "live" : i.status === "offline" ? "offline" : i.kind === "phone" ? "connected" : "available",
  }));
  state.selected = id;
  state.error = null;
  push();
};

export const forgetPhone = async (deviceId: string) => {
  state.inputs = state.inputs.filter((i) => i.id !== `phone:${deviceId}`);
  if (state.selected === `phone:${deviceId}`) state.selected = null;
  push();
};

export const refreshInputs = async () => {
  await new Promise((r) => setTimeout(r, 600));
  push();
};

export const onState = (cb: (s: AppState) => void) => {
  stateSubs.add(cb);
  return () => stateSubs.delete(cb);
};

// The blob's path, shared by the fake camera and the fake tracker.
const t0 = performance.now();
const blob = (t: number) => ({ x: 320 + Math.sin(t) * 140, y: 260 + Math.cos(t * 1.3) * 60 });
const isLive = () => state.inputs.find((i) => i.id === state.selected)?.status === "live";

// A synthetic "camera": a soft gradient room with a hand-sized blob drifting around.
export const onFrame = (cb: (f: Frame) => void) => {
  const c = document.createElement("canvas");
  c.width = 640;
  c.height = 480;
  const g = c.getContext("2d")!;
  const id = setInterval(() => {
    if (!isLive()) return;
    const t = (performance.now() - t0) / 1000;
    const b = blob(t);
    const bg = g.createLinearGradient(0, 0, 640, 480);
    bg.addColorStop(0, "#3a3f47");
    bg.addColorStop(1, "#1f2226");
    g.fillStyle = bg;
    g.fillRect(0, 0, 640, 480);
    g.fillStyle = "#4b5059";
    g.fillRect(380, 60, 200, 260);
    g.fillStyle = "#c99a7d";
    g.beginPath();
    g.ellipse(b.x, b.y, 60, 75, 0, 0, Math.PI * 2);
    g.fill();
    cb({ jpeg: c.toDataURL("image/jpeg", 0.7).split(",")[1], mirrored: true });
  }, 33);
  return () => clearInterval(id);
};

export const onStats = (cb: (s: Stats) => void) => {
  const id = setInterval(() => {
    const live = state.inputs.find((i) => i.id === state.selected)?.status === "live";
    const fps = 29 + Math.round(Math.random());
    cb(
      live
        ? { fps, kbps: 9400, latency_ms: 62 + Math.random() * 8, rtt_ms: 7.4, track_fps: fps, infer_ms: 7 + Math.random() * 2 }
        : { fps: 0, kbps: 0, latency_ms: null, rtt_ms: null, track_fps: 0, infer_ms: null },
    );
  }, 1000);
  return () => clearInterval(id);
};

// An open right hand in hand-size units, wrist at the origin, fingers up (MediaPipe's 21 points).
const OPEN_HAND: [number, number][] = [
  [0, 0],
  [-0.25, -0.1], [-0.42, -0.25], [-0.55, -0.4], [-0.65, -0.52],
  [-0.18, -0.55], [-0.22, -0.8], [-0.24, -0.95], [-0.26, -1.08],
  [0, -0.58], [0, -0.86], [0, -1.03], [0, -1.17],
  [0.17, -0.54], [0.19, -0.79], [0.2, -0.94], [0.21, -1.06],
  [0.32, -0.47], [0.38, -0.65], [0.41, -0.77], [0.44, -0.88],
];

// The 6 s script, by time into the cycle.
const scriptPose = (c: number): PoseId | null => (c < 1.4 ? "open_palm" : c < 2.6 ? "fist" : c < 4.5 ? "thumbs_up" : null);
const FINGERS: Record<PoseId, FingerState[]> = {
  open_palm: ["extended", "extended", "extended", "extended", "extended"],
  fist: ["curled", "curled", "curled", "curled", "curled"],
  thumbs_up: ["extended", "curled", "curled", "curled", "curled"],
  thumbs_down: ["extended", "curled", "curled", "curled", "curled"],
  pinch: ["half", "half", "extended", "extended", "extended"],
  point: ["half", "extended", "curled", "curled", "curled"],
  peace: ["half", "extended", "extended", "curled", "curled"],
  three: ["curled", "extended", "extended", "extended", "curled"],
  grip: ["half", "half", "half", "half", "half"],
};

// A fake tracker: the hand sits over the blob, sways, and follows the script's poses.
export const onHand = (cb: (h: Hand) => void) => {
  let present = false;
  const id = setInterval(() => {
    const t = (performance.now() - t0) / 1000;
    const pose = scriptPose(t % 6);
    const visible = isLive() && pose !== null;
    if (!visible) {
      if (present) cb({ landmarks: null, handedness: null, score: 0, infer_ms: 8, mirrored: true, pose: null, fingers: null, metrics: null });
      present = false;
      return;
    }
    present = true;
    const b = blob(t);
    const size = 150;
    const tilt = Math.sin(t * 0.8) * 0.25;
    const [cos, sin] = [Math.cos(tilt), Math.sin(tilt)];
    const folded = pose === "fist" || pose === "thumbs_up";
    const landmarks = OPEN_HAND.map(([x, y], i): [number, number, number] => {
      // A folded finger's joints pull back towards its knuckle.
      if (folded && i > 4 && i % 4 !== 1) {
        const k = 0.25 + 0.1 * ((i - 1) % 4);
        const [mx, my] = OPEN_HAND[i - ((i - 1) % 4)];
        [x, y] = [mx + (x - mx) * k, my + (y - my) * k];
      }
      const [px, py] = [x * size, y * size];
      return [(b.x + px * cos - py * sin) / 640, (b.y + 80 + px * sin + py * cos) / 480, 0];
    });
    const bend = (f: FingerState) => (f === "extended" ? 172 : f === "half" ? 130 : 60) + Math.sin(t * 3) * 4;
    const metrics = {
      hand_angle: (tilt * 180) / Math.PI,
      thumb_angle: pose === "thumbs_up" ? 18 + Math.sin(t * 2) * 10 : 45,
      pinch_gap: pose === "fist" ? 0.22 : 0.9,
      palm_facing: true,
      bends: FINGERS[pose].map(bend),
    };
    cb({ landmarks, handedness: "right", score: 0.97, infer_ms: 7.5, mirrored: true, pose, fingers: FINGERS[pose], metrics });
  }, 33);
  return () => clearInterval(id);
};

// ---------- gesture control, driven by the same script ----------

let control: Control = {
  engaged: false,
  paused: scene === "paused",
  cursor: false,
  scrolling: false,
  dragging: false,
  pose: null,
  progress: 0,
  engage_pose: "open_palm",
  input_allowed: scene !== "noaccess",
  hotkey: "⌥⌘P",
};
const controlSubs = new Set<(c: Control) => void>();
const firedSubs = new Set<(f: Fired) => void>();
const pushControl = () => controlSubs.forEach((cb) => cb({ ...control }));

const defaults: GestureSettings = {
  engage_pose: "open_palm",
  engage_hold_ms: 1000,
  auto_off_s: 5,
  pose_hold_ms: 300,
  release_gap_ms: 700,
  pause_hotkey: "Alt+Super+P",
  tuning: {
    extended_bend: 150,
    curled_bend: 110,
    pinch_gap: 0.2,
    thumb_tolerance: 60,
    palm_up_only: true,
    palm_up_tolerance: 50,
    palm_facing_only: false,
  },
  motion: {
    cursor_speed: 1,
    flick_jump: true,
    drag_hold_ms: 300,
    scroll_speed: 1,
    scroll_reverse: false,
    swipe_distance: 1.8,
    swipe_window_ms: 350,
    swipe_cooldown_ms: 700,
  },
  hud: true,
  dial: true,
};
const keys = (k: string) => ({ type: "keys" as const, keys: k });
const defaultMappings: Mapping[] = [
  { gesture: "grip", action: { type: "mode", mode: "cursor" }, trigger: "once", interval_ms: 200, cooldown_ms: 800, delay_ms: 0 },
];
const slice = (action: Action, trigger: "once" | "repeat" = "once", label: string | null = null) => ({
  label,
  action,
  trigger,
  interval_ms: 200,
  delay_ms: 400,
});
const defaultDials: Dial[] = [
  {
    name: "Main",
    slices: [
      slice(keys("volume_up"), "repeat"),
      slice(keys("next_track")),
      slice(keys("ctrl+right"), "once", "Next desktop"),
      slice({ type: "mode", mode: "scroll" }),
      slice(keys("volume_down"), "repeat"),
      slice({ type: "mode", mode: "cursor" }),
      slice(keys("ctrl+left"), "once", "Previous desktop"),
      slice(keys("play_pause")),
    ],
  },
];
if (scene === "custom")
  defaultMappings.push(
    { gesture: "peace", action: { type: "open", target: "https://github.com" }, trigger: "once", interval_ms: 200, cooldown_ms: 800, delay_ms: 0 },
    { gesture: "three", action: { type: "shell", command: "say hello from mudra" }, trigger: "once", interval_ms: 200, cooldown_ms: 800, delay_ms: 0 },
    { gesture: "swipe_up", action: { type: "keys", keys: "" }, trigger: "once", interval_ms: 200, cooldown_ms: 800, delay_ms: 0 },
  );

// A rough stand-in for the Rust labels and checks.
const LABELS: Record<string, string> = {
  play_pause: "Play/Pause", volume_up: "Volume up", volume_down: "Volume down", next_track: "Next track",
  prev_track: "Previous track", mute: "Mute", click: "Click", right_click: "Right-click", double_click: "Double-click",
  middle_click: "Middle-click", scroll_up: "Scroll up", scroll_down: "Scroll down",
};
const SYM: Record<string, string> = { ctrl: "⌃", alt: "⌥", shift: "⇧", cmd: "⌘", left: "←", right: "→", up: "↑", down: "↓" };
const actionLabel = (a: Action) =>
  a.type === "keys"
    ? LABELS[a.keys] ?? a.keys.split("+").map((k) => SYM[k] ?? k.toUpperCase()).join("")
    : a.type === "mouse"
      ? LABELS[a.mouse]
      : a.type === "open"
        ? `Open ${a.target.replace(/^https?:\/\/(www\.)?/, "").split("/")[0]}`
        : a.type === "shell"
          ? `$ ${a.command}`
          : a.mode === "cursor"
            ? "Cursor mode"
            : "Scroll";
const infos = (ms: Mapping[]): MappingInfo[] =>
  ms.map((m) => {
    const empty = (m.action.type === "keys" && !m.action.keys) || (m.action.type === "open" && !m.action.target);
    const problem = empty ? "empty shortcut" : null;
    return {
      gesture: m.gesture,
      action: actionLabel(m.action),
      trigger: m.trigger,
      continuous: m.action.type === "mode" && m.action.mode === "scroll",
      ready: !problem,
      problem,
    };
  });
const mappingSubs = new Set<(m: MappingInfo[]) => void>();
let gestureConfig = { gestures: structuredClone(defaults), mappings: structuredClone(defaultMappings), dials: structuredClone(defaultDials) };
export const getGestureConfig = async (): Promise<GestureConfig> => ({
  ...structuredClone(gestureConfig),
  defaults: structuredClone(defaults),
  default_mappings: structuredClone(defaultMappings),
  default_dials: structuredClone(defaultDials),
});
export const setGestureConfig = async (gestures: GestureSettings, mappings: Mapping[], dials?: Dial[]) => {
  gestureConfig = { gestures: structuredClone(gestures), mappings: structuredClone(mappings), dials: structuredClone(dials ?? gestureConfig.dials) };
  mappingSubs.forEach((cb) => cb(infos(gestureConfig.mappings)));
  dial = { ...dialView(), open: dial.open, shown: dial.shown, lit: dial.lit, aim: dial.aim };
  dialSubs.forEach((cb) => cb(structuredClone(dial)));
};

// The dial preview (?dial): every 3 s it opens, the hand drifts to a slice, and lets go.
const dialView = (): DialView => ({
  enabled: gestureConfig.gestures.dial,
  open: false,
  shown: false,
  lit: null,
  aim: [0, 0],
  name: gestureConfig.dials[0]?.name ?? "",
  slices: (gestureConfig.dials[0]?.slices ?? []).map((s) =>
    s ? { label: s.label || actionLabel(s.action), repeat: s.trigger === "repeat" && s.action.type !== "mode", problem: null } : null,
  ),
  chose: null,
});
let dial = dialView();
const dialSubs = new Set<(d: DialView) => void>();
export const getDial = async () => structuredClone(dial);
export const onDial = (cb: (d: DialView) => void) => {
  dialSubs.add(cb);
  return () => dialSubs.delete(cb);
};
const dialStart = performance.now();
setInterval(() => {
  const c = ((performance.now() - dialStart) / 1000) % 3;
  const target = Math.floor((performance.now() - dialStart) / 3000) % 8;
  const a = (target * Math.PI) / 4;
  const r = Math.min(Math.max(c - 0.4, 0) / 0.6, 1) * 1.8;
  const open = c < 1.8;
  const next: DialView = open
    ? { ...dialView(), open, shown: c > 0.15, aim: [Math.sin(a) * r, -Math.cos(a) * r], lit: r > 1 ? target : null }
    : { ...dialView(), chose: dial.open ? dial.lit : null };
  if (JSON.stringify(next) !== JSON.stringify(dial)) {
    dial = next;
    dialSubs.forEach((cb) => cb(structuredClone(dial)));
  }
}, 33);
export const onMappings = (cb: (m: MappingInfo[]) => void) => {
  mappingSubs.add(cb);
  return () => mappingSubs.delete(cb);
};
export const tryAction = async (a: Action) => {
  await new Promise((r) => setTimeout(r, 500));
  if (a.type === "open" && !a.target.includes("://") && a.target !== "Safari") throw `Unable to find application named '${a.target}'`;
};

export const getControl = async () => ({ ...control });
export const getMappings = async () => infos(gestureConfig.mappings);
export const setPaused = async (paused: boolean) => {
  control = { ...control, paused, engaged: paused ? false : control.engaged };
  pushControl();
};
export const requestInputAccess = async () => {
  await new Promise((r) => setTimeout(r, 800));
  control = { ...control, input_allowed: true };
  pushControl();
};
export const onControl = (cb: (c: Control) => void) => {
  controlSubs.add(cb);
  return () => controlSubs.delete(cb);
};
export const onFired = (cb: (f: Fired) => void) => {
  firedSubs.add(cb);
  return () => firedSubs.delete(cb);
};

let lastFire = 0;
setInterval(() => {
  const c = ((performance.now() - t0) / 1000) % 6;
  const live = isLive();
  const raw = live ? scriptPose(c) : null;
  // Stable after the 0.3 s debounce, as in the engine.
  const pose = raw && c - [0, 1.4, 2.6][["open_palm", "fist", "thumbs_up"].indexOf(raw)] >= 0.3 ? raw : null;
  const engaged = !control.paused && live && c >= 1.0;
  const cursor = engaged && scene === "cursor";
  const progress = !control.paused && live && c < 1.0 && pose === "open_palm" ? Math.round(Math.min(c / 1.0, 1) * 20) / 20 : 0;
  const next = { ...control, pose, engaged, progress, cursor };
  if (JSON.stringify(next) !== JSON.stringify(control)) {
    control = next;
    pushControl();
  }
  const fire = (gesture: string, action: string) =>
    firedSubs.forEach((cb) => cb({ gesture, action, error: control.input_allowed ? null : "Mudra needs Accessibility access to press keys" }));
  if (engaged && pose === "fist" && lastFire < 1.4) {
    lastFire = c;
    fire("fist", "Play/Pause");
  }
  if (engaged && pose === "thumbs_up" && c - lastFire >= 0.2) {
    lastFire = c;
    fire("thumbs_up", "Volume up");
  }
  if (c < 1.4) lastFire = 0;
}, 50);
