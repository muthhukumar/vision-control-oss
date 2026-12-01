# Mudra

Control your computer with hand gestures. A desktop app watches a camera, recognises poses and
swipes, and runs actions you configure. An Android phone on a stand can be the camera, so you are
not tied to a laptop webcam or one vendor's ecosystem.

> [!IMPORTANT]
> **This is a self-hosted template, not a hosted service.**
>
> I built Mudra for my own use and publish the source so you can run your own copy.
>
> - There is **no public instance**, no sign-up, and no account you can use.
> - I **do not provide** credentials, API keys, or access to anything of mine.
> - I **do not publish an APK or a signed Mac app** for general use. You build both yourself.
> - It is provided **as-is**: no uptime, support, or update guarantee.
>
> Mudra talks only over your own Wi-Fi. There is nothing to sign up for; build the desktop app and
> the Android app and pair them.

**Status:** personal project. macOS desktop app (Tauri) plus an Android camera app. No cloud, no
accounts, LAN only.

## What's inside

- **Camera input picker** — paired phones plus local cameras (built-in, USB); the choice is
  remembered and switching takes under two seconds
- **Phone as camera** — front camera by default, back camera and mirroring in settings, streaming
  over Wi-Fi at 25+ fps and under 150 ms end to end
- **Discovery and pairing** — mDNS (`_mudra._tcp`), a six-digit code once, then auto-connect and
  reconnect after Wi-Fi drops
- **Hand tracking** — 21 landmarks per frame, rotated ROI, One Euro smoothing, CoreML on macOS with
  a CPU fallback
- **Poses** — open palm, fist, pinch, point, peace, three, thumbs up/down, plus recorded custom
  poses with a similarity warning
- **Swipes and pointer** — palm-centre motion for swipes, an accelerated relative pointer, pinch
  scrolling with a hysteresis latch
- **Engage gesture** — an open palm held for one second toggles control; auto-off after a few
  seconds with no hand
- **Actions** — keys, media keys, mouse, launch and shell, with per-mapping once/repeat, hold,
  interval and cooldown
- **Tune panel** — live finger angles, palm/back detection, pinch gap, thresholds, timings and
  per-mapping behaviour, applied live and saved to `config.json`
- **Menu bar** — standby/active/paused icon, Pause / Show / Quit, and a global ⌥⌘P pause hotkey
- **Protocol** — documented in `docs/protocol.md`

## Architecture

```
Android phone (CameraX) ──WebSocket, JPEG frames──► macOS app (Tauri + Rust)
        ▲                                              ├─ hand tracking (CoreML)
        └──────── mDNS `_mudra._tcp`, 6-digit pairing ──┤ gesture engine
                                                       └─ actions (enigo)
```

- Desktop: Tauri 2 + Svelte 5, Rust backend.
- Android: Kotlin, Jetpack Compose, CameraX, a foreground camera service.
- LAN only. No cloud, no analytics, no accounts.

## Requirements

| | Required | Notes |
|---|---|---|
| macOS | 14+ | CoreML hand tracking; other platforms get the CPU fallback |
| Rust | Stable | Desktop build |
| Node.js | 20+ | Desktop build (Svelte/Vite) |
| Xcode command line tools | Yes | Desktop build |
| JDK | 17 | Android build |
| Android Studio | Latest stable | Or the command-line SDK |
| Android device | 8.0+ (`minSdk` 26) | `targetSdk` 35 |
| Camera | Yes | Phone, laptop or USB webcam |

## Build the desktop app

```bash
git clone https://github.com/muthhukumar/vision-control-oss.git
cd vision-control-oss/desktop
npm install
npm run tauri build        # or `npm run dev` while developing
```

The app opens a WebSocket server on **47821** and advertises `_mudra._tcp`.

Grant **Accessibility** when macOS asks. It is required to send key and mouse events. Without it the
app shows an "Allow access" banner and actions do nothing.

## Build the Android app

```bash
git clone https://github.com/muthhukumar/vision-control-oss.git
cd vision-control-oss/android

# Recommended: change app/build.gradle.kts
#   applicationId = "dev.mudra.app"
# to something you own.

./gradlew assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Grant camera permission. The app finds the desktop over mDNS, or you can type the address. Pair once
with the six-digit code shown on the desktop; after that it reconnects on its own.

Release build, signed with **your** key — create a git-ignored `android/keystore.properties`:

```properties
storeFile=your-release.keystore
storePassword=…
keyAlias=…
keyPassword=…
```

then `./gradlew assembleRelease`.

## First run

1. Start the desktop app. It shows a standby state and a pairing code when a phone connects.
2. Open the Android app, pick the desktop, type the code.
3. Select the phone in the desktop's input list. The preview appears.
4. Hold an open palm for one second to engage. Do it again, or let it time out, to disengage.
5. Open **Tune** to adjust thresholds for your hand, camera distance and lighting.

The starter mappings are in `config.json` (schema 3): fist → play/pause, thumbs up/down → volume.
Edit mappings in the app, not by hand, unless you are changing the schema.

## Configuration

| Setting | Where | Default | Notes |
|---|---|---|---|
| `applicationId` | `android/app/build.gradle.kts` | `dev.mudra.app` | Change it |
| WebSocket port | `desktop/src-tauri` | `47821` | Must be reachable on the LAN |
| Pairing | Desktop UI | 6 digits | Stored as a token on the phone |
| Gestures and timings | Tune panel | see `config.json` | Saved per desktop |
| Pause hotkey | `config.json` | `⌥⌘P` | Global |

## Privacy and ethics

- **The camera is live while streaming.** A phone on a stand can see the room. Stop the stream or
  pause the desktop when you are not using it.
- Frames go only to the paired desktop over your LAN. Nothing is uploaded.
- The app sends **keyboard and mouse input** to your computer. That is a lot of power; pair only
  devices you control, and re-pair if a phone is lost.
- There is no authentication beyond the pairing token. Keep the desktop off untrusted networks.

## Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| Desktop shows no phone | mDNS blocked / different network | Type the desktop address manually |
| Pairing fails | Stale token | Forget the desktop on the phone and pair again |
| Preview is black | Camera permission or another app using it | Grant permission; close other camera apps |
| Actions do nothing | Accessibility not granted | System Settings → Privacy & Security → Accessibility |
| Hand tracking is slow | CoreML unavailable | Expect the CPU fallback; lower the preview resolution |
| Gestures fire while resting | Thresholds too loose | Tune → raise hold times / finger angles |
| `INSTALL_FAILED_UPDATE_INCOMPATIBLE` | Same app ID, different key | Uninstall or change `applicationId` |

## License

MIT. See [LICENSE](LICENSE). Bundled third-party assets and their licenses are listed in
[NOTICE](NOTICE).

The license covers the code. If you publish your own build, please use a different app name and
icon so users do not confuse it with mine.

## Security

Please **do not open public issues for vulnerabilities**. Report them privately with GitHub's
[private vulnerability reporting](../../security/advisories/new). I do not run a public instance,
so reports should be about the code itself.

Mudra accepts unauthenticated WebSocket connections until a phone pairs, and then trusts the token.
Run it on a trusted LAN.

## Contributing

This is a personal project published as a template. **I am not accepting pull requests or feature
requests**, and issues are not monitored. Fork it and make it your own. That is what it is for.
