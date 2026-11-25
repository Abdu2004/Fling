# Stage 5 report — shared UI, design system, screens

Date: 2026-11-25
Status: **UI built and tested headlessly; not viewed in a browser** (no Chrome
on this host). No Tauri bridge yet, so it runs on a mock backend.

## Gate criteria and result

| Criterion | Result |
|---|---|
| Design tokens derived from `design/brand.json`, dark + light themes | Pass (CSS variables + Tailwind v4 theme) |
| Reusable component set | Pass (14 primitives + icons, no UI library dependency) |
| Screens: home, send, receive, transfers, history, sync, settings | Pass |
| QR receive flow with copyable credentials and countdown | Pass (rendered real QR SVG from a payload) |
| Incoming request approval flow | Pass (modal + tests) |
| State handling for discovery, transfers, settings, sync | Pass (Zustand store, 11 tests) |
| App renders and all routes navigate | Pass (1 app-level test) |
| Typecheck and production build | Pass |
| Visual review in a real browser | **Not done** — no Chrome/Playwright |
| Storybook | **Not done** — deviation, explained below |
| Playwright end-to-end | **Not done** — no browser |
| Tauri/native bridge | **Not done** — Stage 6 |

## What was built

`apps/ui`, a Vite 6 + React 19 + TypeScript + Tailwind v4 application shared by
both targets.

### Design system
* Semantic tokens (`bg`, `surface`, `surface-2`, `text`, `muted`, `line`,
  `primary`, `accent`, `success`, `warning`, `danger`) from `design/brand.json`,
  consumed through Tailwind utilities and switched by `data-theme`.
* Light/dark themes; `system` follows `prefers-color-scheme`.
* Components: Button, IconButton, Card, Badge, ProgressBar, Toggle, Field,
  Input, Select, Segmented, EmptyState, ScreenHeader, Modal, Stat,
  DeviceAvatar, Toasts, IncomingRequest, Nav (sidebar on desktop, bottom bar on
  mobile), plus an inline SVG icon set.
* Motion only for entry/progress and disabled by `prefers-reduced-motion`.

### Screens
* **Home** — greeting, send/receive actions, active transfer banner, nearby
  devices, recent transfers, lifetime stats.
* **Send** — searchable nearby devices, target sheet, native file picker,
  selected file list and size, fast-mode indication.
* **Receive** — start/stop, hotspot-starting state, QR code, SSID/password
  copy, join countdown, same-Wi-Fi fallback explanation.
* **Transfers** — aggregate progress, speed/ETA, per-file state, pause/resume/
  cancel, completed history retained in the list.
* **History** — search, direction filter, stats, clear confirmation.
* **Sync** — folder, conflict policy, metered toggle, plan preview (counts,
  bytes, conflicts), blocked state, confirmation before transfer.
* **Settings** — alias, theme, auto-accept, download folder, gallery,
  keep-awake, history on/off + limit, sync + metered policy, trusted
  fingerprints, developer request simulation, version.

### Bridge seam
`src/bridge/types.ts` defines `FlingBridge` with 14 commands and 5 event
streams. `MockBridge` implements it with timers, five fake devices, seeded
history and a realistic transfer simulation. `src/bridge/index.ts` is the only
place Stage 6 needs to change to select a Tauri implementation.

The contract deliberately carries paths, names, sizes and fingerprints only;
file bytes never cross the JavaScript boundary, matching the core invariant.

## Evidence (real output)

```text
$ cd apps/ui && npx tsc --noEmit
TSC_EXIT=0

$ npx vitest run
 ✓ src/App.test.tsx (1 test)
 ✓ src/store/appStore.test.ts (11 tests)
 ✓ src/lib/format.test.ts (5 tests)
 Test Files  3 passed (3)
      Tests  17 passed (17)
   Duration  4.53s

$ npx vite build
vite v6.4.6 building for production...
✓ 50 modules transformed.
dist/index.html                   0.62 kB │ gzip:  0.36 kB
dist/assets/index-fpi_LkgF.css   43.74 kB │ gzip:  7.68 kB
dist/assets/index-B-UQDz5p.js   306.98 kB │ gzip: 94.63 kB
✓ built in 2.14s
BUILD_EXIT=0
```

The app test walks the real DOM through every important path: boot with
discovery and seeded history → open the send sheet for a device → start
receiving and assert the QR/SSID render → stop receiving → filter history →
rename the device and save → simulate and accept an incoming request → land on
a completed receive.

Store tests cover send success/failure, pause/resume/cancel, accept/decline,
settings validation, metered sync blocking, sync start, clear history and
receive start/stop.

## Problems found and fixed

1. **`MockBridge` had a private `history` field and a `history()` method.**
   TypeScript rejected the duplicate; renamed the field to `historyEntries`.
2. **Non-demo, non-instant discovery returned an empty device list**, which
   made the pause/resume test fail on an undefined peer. Discovery now
   publishes immediately unless demo mode is on.
3. **Ambiguous assertion in the app test** (`/Receiving/` matched both the
   direction label and the untiled status). The test now asserts on all
   matches, keeping the intent without a brittle selector.
4. **`ProgressBar` had a leftover invalid `class` attribute** from drafting;
   removed before typecheck.

## Deviations from the stage plan

The architecture table listed Storybook and Playwright for Stage 5. Neither was
built:

* **Storybook** would add a large dev dependency and its value here is visual
  review, which this host cannot do. Component behaviour is instead covered by
  Testing Library.
* **Playwright** requires a browser; `Chrome: not found` and no download was
  attempted. Adding a browser-based suite that cannot run would not be
  verification.

This is recorded as a gap, not a pass. `npm run dev` serves the app on
`localhost:1420` for a human to review.

## Limitations (explicit)

* **Never viewed.** No screenshot, no browser render, no check of spacing,
  contrast or responsive breakpoints. The build proves it compiles, not that
  it looks right.
* **Mock QR is not a real descriptor.** It is JSON in a fake envelope; the
  signed `sha256` tag and expiry from `core/src/qr.rs` are not reproduced, so
  a real Fling device could not scan it.
* **No native bridge.** Nothing is persisted; reloading resets settings and
  history. No real filesystem access; the file picker yields names and sizes
  only.
* **No real discovery or hotspot.** Devices, peer joins and incoming requests
  are simulated.
* **No mobile/desktop device testing**, no touch-specific validation and no
  formal accessibility audit. Dialogs trap Escape and backdrop clicks but do
  not implement a full focus trap.
* **No i18n**, no Android back-button handling, no Windows tray integration.
* **Bundle is unoptimised** (single 307 kB chunk). Code-splitting was not a
  Stage 5 requirement.
