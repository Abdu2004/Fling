# Stage 4 report — device features: sync, history, settings

Date: 2026-11-25
Status: **core modules verified on this host; Android/Windows integrations and
UI wiring are not built**.

## Gate criteria and result

| Criterion | Result |
|---|---|
| Folder scan applies ignore rules, skips symlinks, stays inside the tree | Pass (11 sync tests) |
| Diff produces Copy/Same/SkipConflict/Rename actions with correct targets | Pass |
| Metered policy gates a plan | Pass |
| A plan executes through the real transfer engine, only changed files sent | Pass (`core/tests/connect.rs`) |
| History persists, searches, prunes and totals completed bytes | Pass (8 tests, real SQLite file) |
| Settings save atomically, mode 0600, validate, quarantine corrupt files | Pass (8 tests) |
| Android media index / share sheet / foreground service compile | **Not verified** — no Android SDK |
| UI uses any of this | **Not built** — `apps/ui` and `apps/tauri` are empty |

## What was built

### `core/src/sync.rs`

* `scan_folder` walks a tree without `unsafe`, skips symlinks and unreadable
  entries, caps at 100 000 files, and returns `/`-separated relative paths.
* `IgnoreRules` (defaults: `.git`, `node_modules`, `.DS_Store`, `Thumbs.db`,
  `desktop.ini`, `*.tmp`, `*.part`, `~$*`, `.fling`) matched per path component;
  custom patterns can be added.
* `SyncPlan::build` diffs local against a remote index. Same = equal size and
  mtime within 2 s (FAT tolerance). Conflicts follow `ConflictPolicy`:
  * `Skip` (default) — leave remote alone;
  * `Overwrite` — re-send;
  * `Rename` — `report.pdf` → `report (1).pdf`, skipping names already present
    remotely.
* `build_with_network` blocks the plan with `SyncBlockReason::Metered` when the
  caller reports a metered link and policy is `Ask`/`Never`.
* `send_files()` yields `SendFile` values with the rename target as the wire
  name, so the existing orchestrator needs no changes.

Sync is **one-way** (this device → peer) and **non-destructive**: remote-only
files are not deleted or moved.

### `core/src/history.rs`

* SQLite via `rusqlite` with the `bundled` feature (no system dependency).
* Table `transfers` stores direction, peer alias/fingerprint, filename, bytes,
  status, timestamp and optional session id. **No file contents and no local
  paths.**
* `record`, `recent`, `get`, `search` (case-insensitive, `%`/`_` escaped),
  `count`, `total_bytes` (completed only), `prune(keep)`, `delete`, `clear`.
* WAL mode, index on `created_unix`, schema-level CHECK constraints on
  direction and status.
* `TransferDirection` / `TransferStatus` are typed; unknown database values
  fall back safely instead of panicking.

### `core/src/settings.rs`

* JSON at `<data_dir>/settings.json`; atomic save via `settings.json.tmp` +
  `fsync` + rename, mode `0600` on Unix.
* Fields: alias, theme, download dir, auto-accept, history enabled/limit, sync
  enabled, metered policy, gallery save, keep-awake, trusted fingerprints.
* Validation: alias 1–32 chars after trim, history limit 1–10 000, fingerprints
  64 hex; trusted list sorted/deduplicated.
* Unknown JSON fields are tolerated, so a newer build's file survives a
  downgrade. Corrupt or invalid files are renamed to `settings.json.corrupt`
  and defaults are used — nothing is silently deleted.

### Android scaffolding (uncompiled)

* `MediaIndex.kt` — paged MediaStore query for images/video/audio with API 33
  permission split; returns content URIs only.
* `ShareActivity.kt` — `ACTION_SEND` / `ACTION_SEND_MULTIPLE`, forwards URIs.
* `TransferService.kt` — `dataSync` foreground service with a low-importance
  progress notification, no transfer state of its own.

## Evidence (real output)

Sync plan through the real engine:

```
$ cargo test --test connect
test sync_plan_sends_changed_files_and_renames_conflicts ... ok
```

The test scans a folder, marks one file unchanged (same size/mtime) and one
changed, plans with `Rename`, sends only one file, verifies the receiver got
`changed (1).txt` with the new contents and that neither `same.txt` nor
`changed.txt` was written.

Full gate:

```
$ cargo fmt --check
FMT_EXIT=0

$ cargo clippy --all-targets -- -D warnings
Finished `dev` profile ... in 0.47s
CLIPPY_EXIT=0

$ cargo test --all-targets
lib:        82 passed   (includes 11 sync, 8 history, 8 settings, 9 connection, 4 QR)
connect:     2 passed
loopback:    6 passed
transfer:    6 passed
TEST_EXIT=0
```

## Problems found and fixed

1. **Settings loader pattern guard.** `Ok(mut settings) if settings.validate()`
   cannot borrow mutably inside a guard; rewritten as an explicit match arm.
   Found by the compiler, not by luck.
2. **No test-only shortcuts in history.** The store is exercised against a real
   file and reopened, so WAL and schema migration are actually covered.
3. **Sync test assumed entry order.** Entries follow the sorted scan order;
   the test now looks up by path instead of index, which is also how callers
   should use it.

## Limitations (explicit)

* **No UI or Tauri commands.** Sync, history and settings are library APIs;
  nothing calls them from an app yet. Stage 5/6 wiring is required.
* **History is not recorded automatically.** The orchestrator emits events;
  the future shell must translate terminal events into `HistoryStore::record`.
  Without that, the history stays empty in a running app.
* **No gallery write-back.** `save_to_gallery` is a setting only; MediaStore
  insert for received files is not implemented.
* **Metered detection is caller-supplied.** Core takes a `metered: bool`; the
  Android `ConnectivityManager.isActiveNetworkMetered` and Windows
  `NetworkCostType` bridges are not written.
* **Sync has no delete propagation, no two-way merge, no scheduling.** It
  plans a one-shot push.
* **Android Kotlin is uncompiled** — permission flows, `LocalOnlyHotspot`
  behavior and foreground-service start restrictions need a device.
* **No app indexing**, despite the Stage 4 name; only media indexing is
  scaffolded.
* **Windows has no stage-4 native work** (no tray/toast), only the Stage 3
  hotspot/firewall crate.
