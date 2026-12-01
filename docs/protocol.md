# Mudra phone ↔ desktop protocol (v1)

The desktop runs a WebSocket server on **TCP 47821** and advertises it over mDNS as
`_mudra._tcp` with TXT records `id` (desktop id), `name` (display name), `v` (protocol version).
The phone connects to `ws://<host>:47821/`.

Code: desktop `desktop/src-tauri/src/protocol.rs`, phone `android/app/src/main/java/dev/mudra/app/Protocol.kt`.

## Control messages (JSON text frames, tagged by `type`)

### Phone → desktop
| type | fields | when |
|---|---|---|
| `hello` | `v`, `device_id`, `name`, `token` (string or null) | first message after connecting |
| `pair` | `code` (6 digits) | the user typed the code shown on the desktop |
| `pong` | `t` (echoed), `tp` (phone clock, ms) | reply to `ping` |

### Desktop → phone
| type | fields | meaning |
|---|---|---|
| `welcome` | `desktop_id`, `desktop_name` | token accepted |
| `need_pair` | `desktop_name` | unknown phone or stale token; the desktop now shows a code |
| `paired` | `token`, `desktop_id`, `desktop_name` | code accepted; the phone stores the token |
| `pair_failed` | `attempts_left` | wrong code; after 5 misses the desktop shows a new code |
| `stream` | `width`, `height`, `fps`, `quality` | this phone is the selected input: start sending frames |
| `pause` | — | another input is selected: stop the camera |
| `ping` | `t` (desktop clock, ms) | every 2 s; gives round-trip time and the clock offset |
| `error` | `message` | fatal (e.g. version mismatch); the desktop closes the socket |

## Frames (binary)

```
offset  size  field
0       2     magic "MU"
2       1     version (1)
3       1     flags: bit 0 = mirrored (front camera)
4       8     capture time, phone clock, ms since epoch, big-endian i64
12      …     JPEG, upright, long side ≤ max(width, height) from `stream`
```

Latency shown on the desktop = desktop now − (capture time − clock offset), where
offset = `tp` − (`t` + desktop receive time) / 2, smoothed.

## Flow

```
phone                         desktop
  ── hello(token?) ─────────▶
  ◀──────────── welcome         (token ok)          or  ◀── need_pair  → code shown on desktop
                                                        ── pair(code) ─▶
                                                        ◀── paired(token)
  ◀──────────── stream          (when this phone is the selected input)
  ── frame, frame, … ───────▶
  ◀──────────── pause           (user picked another input)
```

The phone drops frames instead of queueing when more than 256 KB is waiting to be sent, so
latency stays low on a slow network.
