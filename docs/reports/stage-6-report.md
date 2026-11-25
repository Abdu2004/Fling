# Stage 6 report — Tauri shell, desktop boot, installer

Date: 2026-11-25
Status: **Linux desktop shell builds, boots and bundles a `.deb` (debug).**
Windows/macOS/Android artifacts and real two-device transfers through the shell
are **not verified**.

## Gate criteria and result

| Criterion | Result |
|---|---|
| Tauri 2 shell with typed commands for every UI action | Pass (15 commands) |
| Core events forwarded to the webview | Pass (9 `fling://*` channels) |
| Settings and history actually persisted by the running app | Pass (files created on boot; tests) |
| Incoming accept/decline wired to the core request flow | Pass (commands + tests; live flow unverified) |
| `cargo fmt`, clippy and all Rust tests clean | Pass (100 tests, clippy `-D warnings`) |
| Desktop binary links | Pass (`target/debug/fling`, 268 MB debug) |
| App launches | Pass under Xvfb; exited only when the 18 s timeout killed it |
| Linux installer bundles | Pass — `Fling_0.1.0_amd64.deb` (69.36 MiB, debug) |
| Real discovery + transfer through the shell between two devices | **Not verified** — single host, fixed port |
| Windows installer / Android APK | **Not built** — no Windows toolchain or Android SDK |
| CI workflow executes | **Not verified** — added but never run |

## What was built

`apps/tauri/src-tauri`, a Tauri 2 crate in the Rust workspace.

### State and lifecycle
* `AppState` owns one `Node`, `Orchestrator`, HTTPS server, multicast
  `Discovery`, SQLite `HistoryStore`, JSON `Settings`, `ConnectionFlow`,
  discovered peers and in-flight session metadata.
* Data goes to the platform app-data directory
  (`~/.local/share/app.fling.desktop` on Linux): `identity.json` (0600),
  `settings.json` (0600), `history.db`, `downloads/`.
* Server binds `0.0.0.0:53317`; if the port is taken the shell starts, reports
  the failure through `fling://error`, and refuses receive/send actions.
* Discovery announces every 3 s and stores peers by certificate fingerprint.

### Commands (15)
`bootstrap`, `discover`, `start_receiving`, `stop_receiving`, `send`,
`pause_transfer`, `resume_transfer`, `cancel_transfer`, `respond_to_request`,
`history`, `clear_history`, `get_settings`, `save_settings`, `plan_sync`,
`start_sync`.

### Events (9)
`fling://devices`, `fling://connection`, `fling://incoming`,
`fling://incoming-accepted`, `fling://incoming-resolved`,
`fling://receive-progress`, `fling://transfer-event`, `fling://history`,
`fling://error`.

### Frontend bridge
`apps/ui/src/bridge/tauri.ts` implements `FlingBridge` with `invoke`/`listen`,
rebuilds transfer snapshots from progress/state events, maps incoming
acceptance to a transfer, and is selected automatically by
`createBridge()` when `__TAURI_INTERNALS__` exists. The browser dev server and
tests keep the mock bridge.

### Core addition
`NodeEvent::UploadAccepted { request_id, session_id }` links the request the
user accepted to the session the receiver created, so the UI can attach
progress to the right transfer. Covered by the existing accept test.

## Evidence (real output)

```text
$ cargo clippy --workspace --all-targets -- -D warnings
Finished `dev` profile ... in 8.06s
CLIPPY=0

$ cargo test --workspace --all-targets
fling-core lib ........ 82 passed
fling-core connect ....  2 passed
fling-core loopback ...  6 passed
fling-core transfer ...  6 passed
fling-desktop lib .....  4 passed
TEST=0

$ cargo build -p fling-desktop
Finished `dev` profile ... in 1m 26s
BUILD=0
-rwxr-xr-x ... 268M target/debug/fling

$ timeout 18s xvfb-run -a env WEBKIT_DISABLE_COMPOSITING_MODE=1 \
    WEBKIT_DISABLE_DMABUF_RENDERER=1 ./target/debug/fling
APP_EXIT=124          # killed by timeout, i.e. it stayed running
~/.local/share/app.fling.desktop:
  downloads/  history.db  history.db-wal  identity.json  mediakeys/
  settings.json  storage/  WebKitCache/

$ npx @tauri-apps/cli@^2 build --debug --bundles deb
Finished 1 bundle at:
  target/debug/bundle/deb/Fling_0.1.0_amd64.deb (69.36 MiB)
BUNDLE=0
```

`.deb` metadata:

```
Package: fling
Version: 0.1.0
Architecture: amd64
Depends: libwebkit2gtk-4.1-0, libgtk-3-0
Description: Fast, private, offline file sharing
usr/bin/fling
usr/share/icons/hicolor/{32x32,64x64,128x128,128x128@2x}/apps/fling.png
```

The first boot created the identity, default settings and the SQLite database
without external calls, confirming startup wiring beyond a compile check.

## Problems found and fixed

1. **Startup panic: “there is no reactor running”.** `tokio::spawn` was called
   from Tauri's `setup`, which is outside a Tokio runtime. All forwarders now
   use `tauri::async_runtime::spawn`. Only running the binary revealed this.
2. **`beforeBuildCommand` resolved to the wrong directory.** Tauri runs it from
   `apps/tauri`, not `src-tauri`; `../../ui` pointed at `Fling/ui`. Changed to
   `../ui`, after which bundling succeeded.
3. **Clippy:** `sort_by` → `sort_by_key`, and a test's placeholder assignment
   → definite assignment. Fixed rather than allowed.
4. **Dead field warning** on the receive descriptor; it now serves as a
   fallback in the connection snapshot.

## Limitations (explicit)

* **No visual inspection.** The window was never seen or screenshotted; only
  process liveness and on-disk state were checked.
* **No live end-to-end transfer through the shell.** Both instances would bind
  port 53317 and the UI has no manual-add-peer path, so discovery/send were not
  exercised against a second process.
* **`TauriBridge` has no tests.** The 17 UI tests still run against the mock;
  the adapter is typechecked only.
* **Sync is not usable from the UI.** `start_sync` needs a peer id the UI never
  sends; plans use an empty remote index, so every file appears new. The core
  lacks remote-folder indexing.
* **QR join tokens are still not enforced** by the server; Stage 3's gap is
  unchanged.
* **Alias changes require a restart**, since the node's config is immutable
  while running. The UI is told this via an error event.
* **File picking is not native.** The browser file input provides names, not
  paths; the dialog plugin is not wired, so `send` from the real UI will fail
  on missing paths until that lands.
* **Debug installer only.** 69 MiB with a 268 MB binary; no release build,
  signing, AppImage, MSI, or APK.
* **Windows/macOS/Android unbuilt.** No cross toolchains or SDKs here.
* **CI workflow added but never run**; its Linux dependency list mirrors this
  host, but runner differences are untested.
* **Fixed port and single instance.** No fallback when 53317 is occupied and no
  way to run two Fling windows on one machine for testing.
