# Stage 6 report — Tauri shell, desktop boot, installer

Date: 2026-11-25
Status: **Linux desktop shell builds, boots and bundles a `.deb` (debug).**
Windows/macOS/Android artifacts and real two-device transfers through the shell
are **not verified**.

## Gate criteria and result

| Criterion | Result |
|---|---|
| Tauri 2 shell with typed commands for every UI action | Pass (21 commands) |
| Core events forwarded to the webview | Pass (9 `fling://*` channels) |
| Settings and history actually persisted by the running app | Pass (files created on boot; tests) |
| Incoming accept/decline wired to the core request flow | Pass (commands + tests; live flow unverified) |
| `cargo fmt`, clippy and all Rust tests clean | Pass (105 tests, clippy `-D warnings`) |
| Desktop binary links | Pass (`target/debug/fling`, 268 MB debug) |
| App launches | Pass under Xvfb; exited only when the 18 s timeout killed it |
| Native file/folder pickers return paths and sizes | Pass (commands compile; bridge/UI tested with the simulator) |
| Metadata-only file listings (`list_roots`/`list_directory`/`list_media`) | Pass (commands compile; browser uses the mock; native listing not visually exercised) |
| Remote sync index and destination | Pass (loopback handshake → chunk → finalize into `<data_dir>/sync/…`, then index sees it) |
| Transfer between two shell instances | Pass (`tests/shell_transfer.rs`, 1 MiB real TLS, hashes compared) |
| Linux installer bundles | Pass — `Fling_0.1.0_amd64.deb` (72.03 MiB, debug) |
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

### Commands (21)
`bootstrap`, `discover`, `start_receiving`, `stop_receiving`, `send`,
`pick_files`, `pick_folder`, `list_roots`, `list_directory`, `list_media`,
`open_path`, `pause_transfer`, `resume_transfer`, `cancel_transfer`,
`respond_to_request`, `history`, `clear_history`, `get_settings`,
`save_settings`, `plan_sync`, `start_sync`.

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
  target/debug/bundle/deb/Fling_0.1.0_amd64.deb (72.03 MiB)
BUNDLE=0

$ Xvfb :99 -screen 0 1280x900x24 &
$ timeout 12s env DISPLAY=:99 WEBKIT_DISABLE_COMPOSITING_MODE=1 \
    WEBKIT_DISABLE_DMABUF_RENDERER=1 FLING_DATA_DIR=/tmp/fling-ui-test \
    FLING_PORT=54888 ./target/debug/fling
APP_EXIT=124          # still running when the timeout stopped it
/tmp/fling-ui-test: history.db  identity.json  settings.json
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

## Follow-up 3 — adaptive UI and Files shell

The desktop shell was rebuilt after the Stage 5 adaptive/Files pass. Asset
protocol support is enabled for previews (`protocol-asset`), the CSP allows
`asset:` for images, media and frames, and four metadata commands were added
(`list_roots`, `list_directory`, `list_media`, `open_path`). The shell now has
21 commands. The UI production bundle is 361 kB (110 kB gzip).

The boot test above re-ran with the new binary; Playwright screenshots in
`docs/reports/screens/` exercise the UI in Chromium, not inside WebKit. Native
listing, opening real files and Android/Windows drive enumeration remain
unverified on hardware.

## Follow-up 1 — native picker and two-instance transfer

**Native picker.** `pick_files` opens the OS dialog through
`tauri-plugin-dialog`, returns `{ name, size, path }` for selected files, and
`pick_folder` returns a directory path. `FlingBridge` gained `pickFiles()` and
`pickFolder()`; the send sheet and sync screen call them through the store.
The browser mock returns sample files and a folder so the preview still works.

**Two-instance transfer.** `state::AppState::build(data_dir, port, discovery,
auto_accept)` can now run without Tauri, and `send_paths()` is shared by the
command and tests. `tests/shell_transfer.rs` starts two complete shell states
in one process with separate app-data directories, an ephemeral port and
auto-accept, injects the receiver as a peer, sends a 1 MiB payload through the
same path the `send` command uses, and asserts the session reaches `Done`, the
received bytes match exactly, and both profiles wrote identity/settings/history.

```text
$ cargo test --test shell_transfer
running 1 test
test two_local_shell_instances_complete_a_transfer ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

$ cargo test --workspace --all-targets
core lib 82 · connect 2 · loopback 6 · transfer 6
shell lib 4 · shell_transfer 1        TEST=0

$ cd apps/ui && npx vitest run
Tests  18 passed (18)
```

This is a real transfer over TLS between two shell instances, but it is driven
by the test, not by clicking the UI. The OS dialog itself cannot be exercised
headlessly; only its command/bridge wiring is compiled and the mock path is
tested.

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
* **No UI-driven transfer.** Two shell instances now transfer in an automated
  test (ephemeral ports, injected peer), but discovery between two running
  windows and clicking through the UI were not exercised.
* **`TauriBridge` has no tests.** The 17 UI tests still run against the mock;
  the adapter is typechecked only.
* **Sync works but is not visually verified.** The screen selects a real peer,
  fetches its index over the fast channel, and sends to a fixed
  `<data_dir>/sync/<folder name>` destination. No scheduler, deletions or
  two-way merge. The sync interaction was exercised through Testing Library,
  not by looking at the running app.
* **The join-token gate is wired but not surfaced.** Core rejects unsigned
  uploads when a token is configured and `send` accepts an optional
  `joinToken`, but settings cannot set a token and there is no QR scanner.
* **Alias changes require a restart**, since the node's config is immutable
  while running. The UI is told this via an error event.
* **The native dialog is not interactively tested.** The commands link and
the UI calls them, but opening a real GTK file chooser under Xvfb was not
attempted; a headless dialog could hang.
* **Two shell windows still cannot discover each other**: production always
binds port 53317 for both HTTP and discovery. The test bypasses discovery with
an injected peer.
* **Debug installer only.** 69 MiB with a 268 MB binary; no release build,
  signing, AppImage, MSI, or APK.
* **Windows/macOS/Android unbuilt.** No cross toolchains or SDKs here.
* **CI workflow added but never run**; its Linux dependency list mirrors this
  host, but runner differences are untested.
* **Fixed port and single instance.** No fallback when 53317 is occupied and no
  way to run two Fling windows on one machine for testing.

## Android and no-demo build follow-up (2026-11-28)

* Generated the Tauri Android project with SDK 35, build-tools 35.0.0, NDK
  27.0.12077973, JDK 25 and all four Rust Android targets.
* Fixed two portability blockers: `pick_folder` is desktop-only in the dialog
  plugin (Android now returns a typed unsupported error), and the Rust library
  needed `#[cfg_attr(mobile, tauri::mobile_entry_point)]`.
* Built `app-universal-debug.apk`: package `app.fling.desktop`, version 0.1.0,
  minSdk 24, targetSdk 37, native code `arm64-v8a`, v2 signature verified,
  212 MB with debug symbols.
* Rebuilt the Linux debug `.deb` (72.02 MiB) and booted it under Xvfb for 12 s;
  it created `identity.json`, `settings.json` and `history.db`.
* Release UI bundles now replace the demo bridge with a stub. `dist` contains
  no sample device names, file names or mock transfer records.
* Rust tests: 105 passed. UI: 25 passed. Typecheck and production build pass.
* **Not verified:** the APK was never installed on a device or emulator, so
  Android startup, SAF/media access, mDNS discovery and Android transfers are
  unproven. Folder picking and sync destination selection do not work on
  Android yet.
