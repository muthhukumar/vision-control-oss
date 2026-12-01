# Mudra — Spec & Plan

Mudra (Sanskrit: a symbolic hand gesture) turns hand gestures into computer actions.

## Context
Control the computer with hand gestures, without being tied to one vendor's ecosystem. The laptop is usually closed (external monitor + mouse) and there is no webcam yet, so an Android phone on a stand by the monitor is the main camera; the laptop's own camera (or any USB webcam) can be selected instead.

---

## Spec

**Problem:** Using the keyboard and mouse for everything is slow for common actions (switching spaces, media, scrolling, shortcuts). A camera that is always on and watches for hand gestures can trigger any action without touching anything. **Who it's for:** you, on your Mac first; the code must stay portable to Windows and Linux.

### v1 features (each with an acceptance check)

**Input & connection**
0. **Camera input picker:** the desktop app lists every input (paired phones plus local cameras such as the laptop's built-in camera or a USB webcam) and you pick which one feeds it. The choice is remembered. *Check:* switching inputs in the app swaps the live feed within 2 s.
1. **Phone as camera:** an Android app streams camera frames to the desktop over the same Wi-Fi network. It uses the front camera by default, because the phone faces you from the monitor; you can switch cameras and mirroring in settings. *Check:* desktop preview runs at ≥25 fps with ≤150 ms end-to-end latency.
2. **Auto-discovery + pairing + auto-connect:** the desktop advertises itself with mDNS, and you pair once with a 6-digit code. After that, opening the phone app connects without a tap, and it reconnects on its own after Wi-Fi drops. *Check:* closing and reopening the phone app reconnects within 3 s.
3. **Hand tracking on the desktop:** 21 landmarks per frame, with smoothing. *Check:* the landmark overlay follows your hand without visible jitter.

**Recognition**

4. **Engage gesture (toggle + auto-off):** a configurable pose, by default an open palm held 1 s, turns control on. Control turns off when you repeat the pose, or after N s (default 5) with no hand in view. *Check:* nothing fires while disengaged.
5. **Built-in gestures:** poses (open palm, fist, pinch, point, peace, thumbs up/down, 3-finger) and swipes (left/right/up/down). *Check:* each is recognized in ≥9 of 10 tries in normal room light.
6. **Custom gestures:** you record a pose by holding it for about 3 s, and the app learns it. If the new pose is too similar to an existing gesture, the app warns you. *Check:* the recorded pose is recognized and doesn't fire on the built-in poses.
7. **Quick calibration + sliders:** a 30 s guided setup (palm, fist, pinch, swipe, once each) sets the recognition thresholds. Sliders then adjust cursor speed, swipe sensitivity, hold time and auto-off time. *Check:* after calibration, the accuracy in feature 5 holds for your hand and distance.

**Actions**

8. **Gesture → action mapping UI:** each gesture can be assigned:
   - a keyboard shortcut or media key
   - a mouse action (click, right-click, scroll)
   - launch an app, file or URL
   - a shell command

   *Check:* you can add, edit and delete mappings, and they take effect without a restart.
9. **Trigger modes per mapping:** **once** (fire, then cooldown) or **hold-to-repeat** (fire every N ms while the pose is held, for example volume). *Check:* thumbs-up held for 2 s raises the volume about 10 steps at a 200 ms interval.
10. **Cursor and pinch, told apart by mode:**
    - **Cursor mode** (point pose): the hand moves the cursor like a trackpad. A quick pinch clicks; pinch-hold + move drags.
    - **Outside cursor mode:** pinch + move up/down scrolls smoothly.

    *Check:* you can reliably click a 32 px target, drag a window across the screen, and scroll a long page.
11. **Starter mappings (editable):** applied on first run:

    | Gesture | Action |
    |---|---|
    | Swipe left/right | Switch desktop space |
    | Fist | Play/pause |
    | Thumbs up/down (hold-to-repeat) | Volume up/down |
    | Point | Cursor mode |
    | Pinch + move | Scroll |

    *Check:* a fresh install works with these mappings and no setup beyond pairing.

**Always-on & UX**

12. **Tray app + HUD:** runs from the menu bar or tray. A small overlay in a screen corner shows the engaged state and flashes the name of each recognized gesture, fading out in about 1 s. A global hotkey pauses everything. *Check:* the hotkey stops all actions immediately.
13. **Start at login + pause on lock/sleep:**
    - The desktop app launches with your Mac.
    - When the Mac locks or sleeps, the desktop stops processing and tells the phone to stop streaming.
    - Streaming resumes when you unlock.

    *Check:* locking the Mac stops the phone's camera within 2 s.
14. **Efficiency:** idle mode (no hand in view) processes about 5 fps. *Check:* desktop idle CPU is under 5% and active CPU is under 20%.
15. **Export/import config:** mappings, custom gestures and settings, as a single `.mudra` (JSON) file. *Check:* exporting, wiping the config and importing restores identical behavior.

### Non-goals for v1
- Per-app profiles (the config schema leaves room for them)
- Windows/Linux builds
- Two-hand gestures
- Air-drawn paths
- iOS app
- Absolute-pointing cursor
- Sound or phone haptics
- Cloud sync

### Key flows
1. **First run:**
   1. Install the desktop app; grant the macOS Accessibility permission.
   2. Open the Android app; it lists your Mac.
   3. Enter the code shown on the Mac.
   4. The live preview appears, then the 30 s calibration runs.
   5. The starter mappings are active.
2. **Map a gesture:**
   1. Open Settings → Gestures → "Add mapping".
   2. Pick a built-in gesture or "Record new".
   3. Pick an action, and choose "once" or "hold-to-repeat".
   4. Save; the mapping is live immediately.
3. **Daily use:**
   1. The Mac boots and the tray app starts.
   2. Open the phone app on its stand (plugged in); it auto-connects.
   3. Hold an open palm; the HUD shows "Active".
   4. Swipe to switch spaces, point to move the cursor, pinch to click.
   5. Drop your hand; control auto-disengages after 5 s.
   6. Locking the Mac stops streaming.

### Data
- **Desktop:** the OS config directory (`~/Library/Application Support/Mudra/`) holds:
  - `config.json`, with a schema version: settings, calibration thresholds, engage gesture, and mappings (each mapping: `gesture_id`, `action`, `trigger: once|repeat`, `interval_ms`, `cooldown_ms`, plus a reserved `profile`)
  - `gestures/*.json`: custom gesture landmark samples
  - `pairing.json`: paired phone IDs and tokens
- **Phone:** the paired desktop, its token and the camera choice, in DataStore.
- No video is ever saved to disk or leaves your local network.

### Constraints & decisions
| Decision | Reason |
|---|---|
| Rust + Tauri 2 desktop, Svelte UI | Cross-platform, small and low-idle; your choice |
| Tracking on the desktop with ONNX Runtime (`ort` crate) and MediaPipe palm-detection + hand-landmark models converted to ONNX | One pipeline for the phone now and a webcam later; no vendor lock-in |
| Phone sends JPEG frames (640×480, about 30 fps) over a WebSocket; a control channel on the same socket carries pause/resume | Simple and robust; about 1–2 MB/s on Wi-Fi; easy to swap for H.264 later |
| `enigo` for keyboard/mouse; `open` for apps/URLs; `std::process` for shell; behind an `ActionExecutor` trait | Cross-platform input injection, with OS-specific parts isolated |
| `FrameSource` trait with `PhoneStream` and `LocalCamera` (`nokhwa`, AVFoundation on macOS) | Phone, laptop camera and USB webcams are interchangeable inputs |
| Built-in poses use rules on finger extension; custom poses use k-NN on normalized landmarks; swipes and scroll use palm velocity | Reliable, explainable, and needs no training pipeline |
| Explicit modes (disengaged → engaged → cursor) in one state machine | Resolves pinch overloading and prevents accidental triggers |
| Pose hold of about 300 ms, plus a per-mapping cooldown | Debounces flicker between poses |
| Android: Kotlin + Jetpack Compose + CameraX, with a camera foreground service | Matches your Android stack; keeps streaming with the screen dimmed |
| `tauri-plugin-autostart`; lock/sleep detection behind an OS trait (macOS: `NSWorkspace` notifications) | Portable, with one small OS-specific piece |
| Animations at 150–300 ms (HUD, mode changes, editor lists, calibration steps) | Your design rule |

### Open questions
- Minimum Android version? *Default: API 26+.*
- Should hold-to-repeat accelerate the longer you hold? *Default: no, fixed interval.*

### Suggested first milestone
**Phase 1 — "See the feed":** the phone app streams to the desktop, and the desktop app shows the live feed from the selected input (phone or laptop camera) with an fps/latency readout. This proves the transport and latency first.

---

## Implementation plan

### Repo layout
```
vision-control/
  SPEC.md
  desktop/                 Tauri 2 app
    src/                   Svelte UI: settings, preview, mapping editor, calibration, HUD window
    src-tauri/src/
      capture/             FrameSource trait, phone_stream.rs (WebSocket server, JPEG decode)
      net/                 mdns.rs, pairing.rs, control.rs (pause/resume to phone)
      tracking/            palm_detector.rs, landmarks.rs (ort), smoothing.rs (One Euro)
      gestures/            features.rs, builtin.rs, custom_knn.rs, motion.rs (swipe/scroll), calibration.rs
      engine/              mode state machine, debounce, cooldown, repeat timer, fps throttle
      actions/             ActionExecutor trait, input (enigo), launch, shell
      system/              autostart, lock/sleep watcher (per-OS)
      config/              schema, load/save, hot reload, export/import, starter mappings
    models/                palm_detection.onnx, hand_landmark.onnx
  android/                 Kotlin + Compose app (CameraX, NsdManager, OkHttp WebSocket, foreground service)
  docs/protocol.md         messages: hello / pair / frame / pause / resume / heartbeat
```

### Phases
1. **Phase 1 — See the feed** *(current)*
   - Android app: CameraX capture, front/back switch, JPEG over WebSocket, mDNS discovery, 6-digit pairing, auto-connect/reconnect, foreground service
   - Tauri app: WebSocket server, mDNS advertising, pairing UI, input picker (phones + local cameras), live preview with fps/latency readout
2. **Phase 2 — See my hand:** ONNX tracking pipeline (palm detector + landmarks), One Euro smoothing, landmark overlay on the preview
3. **Phase 3 — First actions:** built-in poses, engage/mode state machine, keyboard and media actions, starter mappings, tray icon, pause hotkey
4. **Phase 4 — Full control:** swipes, cursor mode, pinch click/drag/scroll, hold-to-repeat, mapping editor with all action types, HUD
5. **Phase 5 — Custom + always-on:** custom gesture recording, calibration, autostart, pause on lock/sleep, export/import, idle throttling, install with the `install-mac-app` skill

Every phase ends by updating `~/Sefira Library/Mudra — Architecture.md`.

### Verification
- **Unit tests:**
  - Classifiers and motion detection, run against recorded landmark fixtures (JSON from real sessions)
  - The mode state machine (engage, auto-off, cursor mode, pinch disambiguation, repeat timer)
  - Config migration and export/import round-trip
- **End to end** (phone on its stand, same Wi-Fi):
  - Check fps and latency on the readout.
  - Do the 10-tries-per-gesture check, and test each action type.
  - Test click, drag and scroll in cursor mode.
  - Lock the Mac and check that streaming stops.
  - Reboot and check that the app autostarts.
  - Measure CPU in Activity Monitor, idle and active.
- **Android:** build with Gradle; install with `adb`; test reconnecting after toggling Wi-Fi and when the screen dims.
