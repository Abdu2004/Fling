# Fling UI

Shared React + TypeScript interface for the Windows and Android apps.

> **Stage 5 status:** every screen is built and tested, but it runs against an
> in-memory bridge. The Tauri command layer, Storybook and Playwright do not
> exist yet. See `docs/reports/stage-5-report.md`.

## Run

```bash
npm install
npm run dev        # http://localhost:1420
npm test           # Vitest + Testing Library, jsdom
npm run typecheck
npm run build      # typecheck + production bundle
```

There is no backend to start. The mock bridge simulates discovery, a hotspot
join, transfers at ~48 MB/s, an incoming request (Settings → Developer
preview → Simulate) and SQLite-free history.

## Structure

```
src/
  App.tsx                 shell: boot, theme, routing, global modals
  index.css               design tokens (dark/light) + Tailwind v4 theme
  types.ts                serialisable domain types shared with the bridge
  bridge/
    types.ts              FlingBridge contract for Stage 6
    mock.ts               MockBridge: timers, fake devices, seeded history
    index.ts              bridge selection point
  store/appStore.ts       Zustand store + actions
  components/             primitives, icons, nav, toasts, incoming request
  screens/                home, send, receive, transfers, history, sync, settings
  lib/format.ts           bytes, speed, duration, relative time
```

## Design system

Tokens come from `design/brand.json` and are exposed as semantic Tailwind
colors (`bg-surface`, `text-muted`, `text-primary`, …) backed by CSS variables.
`data-theme="light|dark"` on `<html>` switches them; `system` follows
`prefers-color-scheme`. All motion is disabled under
`prefers-reduced-motion`.

Reusable pieces: `Button`, `IconButton`, `Card`, `Badge`, `ProgressBar`,
`Toggle`, `Field`, `Input`, `Select`, `Segmented`, `EmptyState`,
`ScreenHeader`, `Modal`, `Stat`, `DeviceAvatar`, `Toasts`, `IncomingRequest`,
`Nav`.

## Bridge contract (Stage 6)

`src/bridge/types.ts` is the seam. A Tauri implementation should:

1. Implement `FlingBridge` with `invoke()` commands and `listen()` events.
2. Convert Rust events (`NodeEvent`, `TransferEvent`, `ConnectionFlow`
   snapshots) into `onDevices`, `onTransfers`, `onConnection`, `onIncoming`
   and `onHistory` callbacks.
3. Keep passing paths/content URIs and metadata only — never file bytes.
4. Map `Settings`, `SyncPlan` and `Transfer` onto the Rust structs. The field
   shapes intentionally mirror `core/src/{settings,sync,history,transfer}.rs`.
5. Swap `createBridge()` in `src/bridge/index.ts`; no screen or store changes.

Commands the shell needs: `discover`, `start_receiving`, `stop_receiving`,
`send`, `pause_transfer`, `resume_transfer`, `cancel_transfer`,
`respond_to_request`, `history`, `clear_history`, `get_settings`,
`save_settings`, `plan_sync`, `start_sync`.

## Known gaps

* The mock QR payload is JSON in a fake `fling://connect/...` envelope — it is
  a visual placeholder, not a valid signed descriptor.
* The file picker is a native `<input type="file">`; it has not been exercised
  in tests and gives no real filesystem path on web.
* No Storybook, no Playwright, no screenshot pass (the build host has no
  browser).
* No mobile viewport/device testing and no formal accessibility audit; labels
  and keyboard handling exist for dialogs and navigation.
