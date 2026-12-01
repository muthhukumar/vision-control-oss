// Typed bridge to the Rust backend. In a plain browser (vite dev without Tauri) it uses the mock,
// so the UI can be designed and screenshotted without a camera.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import * as mock from "./mock";

export type InputStatus = "live" | "starting" | "connected" | "offline" | "available";

export type Input = {
  id: string;
  name: string;
  kind: "phone" | "local";
  status: InputStatus;
};

export type Pairing = { code: string; device_name: string; attempts_left: number };

export type AppState = {
  desktop_name: string;
  addresses: string[];
  port: number;
  inputs: Input[];
  selected: string | null;
  pairing: Pairing | null;
  error: string | null;
};

export type Frame = { jpeg: string; mirrored: boolean };

export type Stats = {
  fps: number;
  kbps: number;
  latency_ms: number | null;
  rtt_ms: number | null;
  /** Frames the hand tracker processed in the last second, and its mean time per frame. */
  track_fps: number;
  infer_ms: number | null;
};

export type PoseId = "open_palm" | "fist" | "pinch" | "point" | "peace" | "three" | "thumbs_up" | "thumbs_down" | "grip";
export type FingerState = "extended" | "half" | "curled";

/** 21 MediaPipe hand landmarks, x/y normalized to the frame (0..1); null when no hand is in view. */
export type Hand = {
  landmarks: [number, number, number][] | null;
  handedness: "left" | "right" | null;
  score: number;
  infer_ms: number;
  mirrored: boolean;
  /** The pose read from this frame alone, before debouncing. */
  pose: PoseId | null;
  /** Thumb to pinky. */
  fingers: FingerState[] | null;
  metrics: Metrics | null;
};

/** The measurements behind a pose, for tuning. */
export type Metrics = {
  /** Wrist → middle knuckle, degrees from straight up on screen; negative leans left. */
  hand_angle: number;
  /** Thumb direction: 0 = straight up, 180 = straight down. */
  thumb_angle: number;
  /** Thumb tip to index tip, in palm lengths. */
  pinch_gap: number;
  palm_facing: boolean;
  /** Thumb to pinky, degrees (180 = straight). */
  bends: number[];
};

export type Tuning = {
  extended_bend: number;
  curled_bend: number;
  pinch_gap: number;
  thumb_tolerance: number;
  palm_up_only: boolean;
  palm_up_tolerance: number;
  palm_facing_only: boolean;
};

export type GestureSettings = {
  engage_pose: string;
  engage_hold_ms: number;
  auto_off_s: number;
  pose_hold_ms: number;
  release_gap_ms: number;
  pause_hotkey: string;
  tuning: Tuning;
  motion: MotionSettings;
  /** The on-screen indicator in the screen's corner. */
  hud: boolean;
  /** Pinch and hold opens the dial. */
  dial: boolean;
};

export type MotionSettings = {
  cursor_speed: number;
  /** A quick flick of the wrist jumps the cursor one cell of a 3×3 screen grid. */
  flick_jump: boolean;
  /** In cursor mode, a pinch held longer than this drags; shorter clicks. */
  drag_hold_ms: number;
  scroll_speed: number;
  scroll_reverse: boolean;
  /** Palm lengths the hand must travel for a swipe. */
  swipe_distance: number;
  swipe_window_ms: number;
  swipe_cooldown_ms: number;
};

export type Action =
  | { type: "keys"; keys: string }
  | { type: "mouse"; mouse: string }
  | { type: "open"; target: string }
  | { type: "shell"; command: string }
  | { type: "mode"; mode: "cursor" | "scroll" | string };

export type Mapping = {
  gesture: string;
  action: Action;
  trigger: "once" | "repeat";
  interval_ms: number;
  cooldown_ms: number;
  delay_ms: number;
  profile?: string | null;
};

/** One slice of a dial. `once` runs when the pinch is let go over it; `repeat` while it's lit. */
export type Slice = {
  label?: string | null;
  action: Action;
  trigger: "once" | "repeat";
  interval_ms: number;
  delay_ms: number;
};

/** Eight slices clockwise from the top; null is empty. */
export type Dial = { name: string; slices: (Slice | null)[] };

export type GestureConfig = {
  gestures: GestureSettings;
  mappings: Mapping[];
  dials: Dial[];
  defaults: GestureSettings;
  default_mappings: Mapping[];
  default_dials: Dial[];
};

/** The dial overlay's state. */
export type DialView = {
  enabled: boolean;
  open: boolean;
  /** Held long enough to be drawn (a quick flick runs without it). */
  shown: boolean;
  lit: number | null;
  /** The hand from the centre; 1 = the inner edge of the slices. */
  aim: [number, number];
  name: string;
  slices: ({ label: string; repeat: boolean; problem: string | null } | null)[];
  /** The slice that ran as the dial closed. */
  chose: number | null;
};

/** The gesture state machine: standby / active, and the pause that overrides both. */
export type Control = {
  engaged: boolean;
  paused: boolean;
  /** Cursor mode: the hand moves the pointer. */
  cursor: boolean;
  /** The scroll pose is held and moving the hand scrolls. */
  scrolling: boolean;
  /** Cursor mode with the pinch holding the mouse button. */
  dragging: boolean;
  /** The pose that counts right now (held past the debounce). */
  pose: PoseId | null;
  /** 0..1 while the engage pose is held towards a toggle. */
  progress: number;
  engage_pose: PoseId;
  /** Whether the OS lets Mudra press keys (macOS Accessibility). */
  input_allowed: boolean;
  /** The pause shortcut, e.g. "⌥⌘P"; null if it couldn't be registered. */
  hotkey: string | null;
};

export type MappingInfo = {
  gesture: string;
  action: string;
  trigger: "once" | "repeat";
  /** Works while held (scrolling) rather than firing. */
  continuous: boolean;
  ready: boolean;
  /** Why it can't run, when `ready` is false. */
  problem: string | null;
};
export type Fired = { gesture: string; action: string; error: string | null };

const GESTURES: Record<string, string> = {
  open_palm: "Open palm",
  fist: "Fist",
  pinch: "Pinch",
  point: "Point",
  peace: "Peace",
  three: "Three fingers",
  thumbs_up: "Thumbs up",
  thumbs_down: "Thumbs down",
  grip: "Ball grip",
  dial: "Dial",
  swipe_left: "Swipe left",
  swipe_right: "Swipe right",
  swipe_up: "Swipe up",
  swipe_down: "Swipe down",
};
export const gestureLabel = (id: string) => GESTURES[id] ?? id;
export const POSES = ["open_palm", "fist", "pinch", "point", "peace", "three", "thumbs_up", "thumbs_down", "grip"];
export const SWIPES = ["swipe_left", "swipe_right", "swipe_up", "swipe_down"];

const tauri = "__TAURI_INTERNALS__" in window;

export const getState = (): Promise<AppState> => (tauri ? invoke("get_state") : mock.getState());
export const selectInput = (id: string): Promise<void> => (tauri ? invoke("select_input", { id }) : mock.selectInput(id));
export const forgetPhone = (deviceId: string): Promise<void> =>
  tauri ? invoke("forget_phone", { deviceId }) : mock.forgetPhone(deviceId);
export const refreshInputs = (): Promise<void> => (tauri ? invoke("refresh_inputs") : mock.refreshInputs());
export const setPreview = (on: boolean): Promise<void> => (tauri ? invoke("set_preview", { on }) : Promise.resolve());
export const getControl = (): Promise<Control> => (tauri ? invoke("get_control") : mock.getControl());
export const getMappings = (): Promise<MappingInfo[]> => (tauri ? invoke("get_mappings") : mock.getMappings());
export const setPaused = (paused: boolean): Promise<void> => (tauri ? invoke("set_paused", { paused }) : mock.setPaused(paused));
export const getGestureConfig = (): Promise<GestureConfig> => (tauri ? invoke("get_gesture_config") : mock.getGestureConfig());
export const setGestureConfig = (gestures: GestureSettings, mappings: Mapping[], dials?: Dial[]): Promise<void> =>
  tauri ? invoke("set_gesture_config", { gestures, mappings, dials }) : mock.setGestureConfig(gestures, mappings, dials);
export const getDial = (): Promise<DialView> => (tauri ? invoke("get_dial") : mock.getDial());
export const tryAction = (action: Action): Promise<void> => (tauri ? invoke("try_action", { action }) : mock.tryAction(action));
export const requestInputAccess = (): Promise<void> => (tauri ? invoke("request_input_access") : mock.requestInputAccess());

type Off = () => void;
const on = <T>(event: string, mockOn: (cb: (v: T) => void) => Off) => (cb: (v: T) => void): Promise<Off> =>
  tauri ? listen<T>(event, (e) => cb(e.payload)) : Promise.resolve(mockOn(cb));

export const onState = on<AppState>("vc://state", mock.onState);
export const onFrame = on<Frame>("vc://frame", mock.onFrame);
export const onStats = on<Stats>("vc://stats", mock.onStats);
export const onHand = on<Hand>("vc://hand", mock.onHand);
export const onControl = on<Control>("vc://control", mock.onControl);
export const onFired = on<Fired>("vc://fired", mock.onFired);
export const onMappings = on<MappingInfo[]>("vc://mappings", mock.onMappings);
export const onDial = on<DialView>("vc://dial", mock.onDial);
/** config.json was edited outside the app and reloaded. */
export const onConfigReloaded = on<null>("vc://config", () => () => {});
