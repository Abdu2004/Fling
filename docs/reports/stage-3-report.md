# Stage 3 report — connectivity, QR, hotspot

Date: 2026-11-25
Status: **core flow verified on loopback; native hotspot and real Wi-Fi are
unverified** (no Android SDK, no Windows toolchain, single Linux host).

## Gate criteria and result

| Criterion | Result |
|---|---|
| QR payload builds, round-trips, rejects tampering, expiry and malformed fields | Pass (4 unit tests) |
| Connection state machine handles hotspot → waiting → joined → left, timeout and fallback | Pass (9 unit tests) |
| A descriptor parsed from its wire payload drives a real pinned TLS transfer | Pass (`core/tests/connect.rs`) |
| Android manifest is structurally valid and private | Pass (`scripts/check-android-manifest.py`) |
| Kotlin plugin compiles | **Not verified** — no Android SDK/NDK/Gradle |
| Windows plugin compiles | **Not verified** — no Windows toolchain |
| Real hotspot, real Wi-Fi, QR scan from a camera | **Not verified** — no hardware |

## What was built

### `core/src/qr.rs`

* `ConnectionDescriptor` with `ssid`, `password`, `host`, `port`,
  `fingerprint`, `token`, `expires_unix`.
* Wire format `fling://connect/<base64url(json)>.<tag>`, tag =
  first 16 hex of `sha256("fling-qr-v1:" || json)`.
* Validation: version, SSID ≤ 32 chars, password ≤ 63 chars, non-empty host
  without whitespace or `/`, non-zero port, 64-hex fingerprint, token ≥ 32
  chars. Expiry is checked at parse time.

**Security model:** the tag detects corruption and casual editing. It is not a
MAC — there is no shared secret before pairing. The actual authentication is
the certificate fingerprint in the payload, pinned by the joining client.

**Join token enforcement (added after this stage):** when `NodeConfig` carries
a `join_token`, every upload route (`prepare-upload`, `upload`, `cancel`, and
the whole `/api/fling/v1` fast channel) rejects requests without a matching
`x-fling-join-token` header (constant-time compare, `401`). `/register` and
`/info` stay open so the device is still discoverable. `PeerClient` and
`Orchestrator::send_with_join_token` attach the header. The UI has no QR
scanner yet, so nothing in the app sets the host token automatically.

### `core/src/connection.rs`

`ConnectionFlow` with explicit `Instant` arguments so timeouts are testable:

* States `Idle → StartingHotspot → WaitingForPeers → PeerJoined`, or
  `SameWifiFallback { reason }` for `NotSupported`, `HotspotFailed`, `TimedOut`.
* Fallback clears SSID/password from the descriptor but keeps host, port and
  fingerprint, so the same QR still works on a shared network.
* Join window starts at `hotspot_ready`, not `start` — hotspot creation time
  does not eat the timeout.
* When the last peer leaves, the window restarts from the departure time.
* Typed `ConnectionError::InvalidTransition` / `HotspotUnavailable` /
  `Descriptor` / `Finished`; no panics on bad ordering.
* `qr_payload()` re-validates and encodes the current descriptor.

### Native scaffolds (uncompiled)

`plugins/android/` — Kotlin library with:

* `HotspotManager` — `LocalOnlyHotspot` reservation, permission checks,
  teardown on stop; OS-owned credentials are read back for the QR.
* `WifiJoiner` — `WifiNetworkSpecifier` request with timeout and cleanup;
  deliberately does not call `bindProcessToNetwork`.
* `FlingConnectionPlugin` — Tauri v2 commands `startHotspot`, `stopHotspot`,
  `joinNetwork`, `connectionState`.
* `MediaIndex`, `ShareActivity`, `TransferService` for Stage 4.

`plugins/windows/` — separate crate (not a workspace member) using the
`windows` crate:

* `hotspot.rs` — `NetworkOperatorTetheringManager` start/stop, credentials,
  client count; `TetheringUnsupported` maps to the Rust fallback.
* `firewall.rs` — inbound TCP rule scoped to the executable, private+public
  profiles, removal path.

`scripts/check-android-manifest.py` — dependency-free static validator.

## Evidence (real output)

Manifest validator:

```
$ python3 scripts/check-android-manifest.py
OK: plugins/android/src/main/AndroidManifest.xml
  permissions: 13 declared, all required ones present
  TransferService: dataSync foreground service, not exported
  ShareActivity: exported, handles SEND and SEND_MULTIPLE
  string resources: 1 referenced, all defined
```

Integration test, real TLS and real bytes:

```
$ cargo test --test connect
running 2 tests
test sync_plan_sends_changed_files_and_renames_conflicts ... ok
test qr_descriptor_drives_a_pinned_transfer ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s
```

`qr_descriptor_drives_a_pinned_transfer` does the full guest path: build
descriptor → encode payload → parse as a scanner would → tamper a byte and
assert rejection → drive `ConnectionFlow` through `hotspot_ready` and
`peer_joined` → send 2 MiB with the parsed fingerprint pinned and the parsed
port → verify SHA-256 → `peer_left` → advance the clock past the join window
and assert fallback clears the hotspot credentials.

Full gate:

```
$ cargo fmt --check
FMT_EXIT=0

$ cargo clippy --all-targets -- -D warnings
Finished `dev` profile ... in 0.47s
CLIPPY_EXIT=0

$ cargo test --all-targets
lib:        82 passed
connect:     2 passed
loopback:    6 passed
transfer:    6 passed
TEST_EXIT=0
```

## Problems found and fixed

1. **Fallback state was lost when a peer disconnected.** `peer_left` on the
   last peer always returned to `WaitingForPeers`, even after a fallback, so
   the UI would show a hotspot that did not exist. Fixed with an explicit
   `fallback` field; covered by
   `unsupported_hotspot_falls_back_and_clears_credentials`.
2. **Join timer never restarted after the last peer left**, so no timeout could
   fire on the second connection attempt. `peer_left(now)` now resets the
   window; the integration test asserts a 179 s tick is a no-op and a 181 s
   tick falls back.
3. **Clippy lints surfaced by the new toolchain** in Stage 2 code
   (`matches!`, `?` in `wait`, `checked_div`, `while let`) were fixed rather
   than suppressed.

## Limitations (explicit)

* **Hotspot never started on a real device.** `LocalOnlyHotspot` permissions,
  OEM quirks, and Android 13+ deprecation are unresolved until an APK runs.
* **Windows plugin never compiled.** WinRT method signatures, the firewall COM
  call and `SetProfiles` typing are best-effort; expect build fixes.
* **No QR camera scan.** Encoding/parsing is tested; scanning is a UI concern
  for Stage 5.
* **No UI path sets or supplies the join token.** The core gate and client
  header are tested, but the desktop settings screen has no token field and
  the app cannot scan a QR code yet.
* **No real Wi-Fi link.** All transfers ran on loopback.
* **No LocalSend interop** with a real LocalSend client for this stage.
* **Tauri shell and UI do not exist yet**, so none of these commands are
  reachable from an app.
