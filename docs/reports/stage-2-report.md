# Stage 2 — Transfer engine

Date: 2026-11-25
Status: **core complete and verified on loopback**; native/UI wiring not started.

## What was built

| Requirement | Implementation |
|---|---|
| Parallel chunk transfer | `core/src/transfer.rs` — up to 16 workers per file, each on its own pooled HTTPS connection |
| Chunk protocol | `core/src/ext_server.rs` — `/api/fling/v1/{handshake,status,chunk,finalize,cancel}` |
| Resume manifest | Receiver: `<download>/<session>/manifest.json` (atomic writes, chunk bitmap). Sender: `<data>/outgoing/<key>.json`, 0600 |
| Pause / resume | Chunk-granular. Workers check a pause flag between chunks; in-flight chunks finish |
| Cancel | Sender stops workers, receiver marks the manifest cancelled |
| Progress | `TransferEvent::{Progress,FileDone,SessionDone,StateChanged,SessionFailed}` with instantaneous speed and ETA |
| Multi-recipient | One `Orchestrator`, independent `SessionControl` per peer; recipients can be added mid-flight |
| Folders | `collect_folder` preserves relative paths; receiver validates every component (`sanitize_relative_path`) and creates the tree |
| No whole-file buffering (fast mode) | Each worker reads one chunk at a time with `seek` + `read_exact` |
| Fallback for standard LocalSend peers | Single-body `/api/send`-style upload path; buffered (documented limitation) |
| State machine | `queued → waiting_accept → sending ⇄ paused ⇄ resumed → done \| failed \| cancelled`; illegal transitions rejected |

Trust boundary: the extension channel carries the same pinned TLS identity as the standard API.
File bytes never cross the JS bridge because no JS layer exists yet.

## Verification actually run

```
cargo test --test transfer
running 6 tests
test folder_transfer_preserves_structure ... ok
test one_sender_to_four_receivers_plus_a_fifth_mid_transfer ... ok
test parallel_fast_transfer_matches_hash ... ok
test cancelling_one_recipient_leaves_the_others_alone ... ok
test transfer_resumes_after_connection_is_killed ... ok
test pause_stops_progress_and_resume_finishes ... ok
test result: ok. 6 passed; 0 failed
```

The resume test kills a real TLS connection through a byte-counting proxy at ~6 MiB,
asserts the first session fails, retries, and checks all of:

- transfer completes with the original SHA-256,
- the receiver still has **one** session directory (the same session resumed),
- the sender's outgoing manifest is removed after success.

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and the unit suite are run in
the final verification pass (see stage-4 report for the combined output).

## Benchmarks (measured, not estimated)

Host: Linux codespace, 2 vCPU, loopback TLS, release build, data under `/tmp`.
Reproduce with `scripts/bench.sh`.

| Scenario | Time | Throughput | Peak RSS |
|---|---:|---:|---:|
| 256 MiB, 1 file, parallelism 1 | 1.064 s | 252.4 MB/s | 34 MB |
| 256 MiB, 1 file, parallelism 4 | 1.059 s | 253.6 MB/s | 60 MB |
| 1 GiB, fast mode | 7.292 s | 147.3 MB/s | 62 MB |
| 1 GiB, standard fallback | 14.737 s | 72.9 MB/s | 1,058 MB |
| 1000 × 64 KiB files | 5.506 s | 12.2 MB/s | 87 MB |
| 1 GiB → 4 receivers | 98.670 s | 43.5 MB/s aggregate | 203 MB |
| **5 GiB, fast mode** | 203.352 s | 26.4 MB/s | **64.9 MB** |

The 5 GiB run is the memory gate: peak RSS stayed at ~65 MB, proving file bytes are not
buffered in memory in fast mode. The standard fallback reads each file whole; its 1 GiB run
peaks at ~1.06 GB, which is exactly why fast mode exists.

The 5 GiB throughput is disk-bound on this loopback filesystem (write of the 5 GiB part file
plus a full re-read at finalize verification), not protocol-bound. It is reported as measured.

### Fixes driven by the benchmarks

1. **Per-request TLS handshakes.** 1000 small files took 174.9 s. Added a per-peer
   keep-alive pool (`PeerClient::checkout`), and skipped the status round trip for fresh
   sessions. Result: 5.5 s (≈32×).
2. **Manifest fsync per chunk.** The receiver re-read and `fsync`ed a growing JSON manifest
   for every chunk. Added an in-memory cache with a 250 ms flush interval; finalize/complete
   forces a flush. Part files plus the bitmap let a restart reconstruct a completed file even
   if the completion flag was not yet flushed.
3. **30 s deadline applied to hash verification.** 1 GiB → 4 and 5 GiB runs failed with
   "request timed out" while finalize hashed the assembled file. Chunk/finalize/upload now
   use a 300 s / 1800 s deadline; metadata keeps 30 s.

## Gate checklist

- [x] Parallel multi-chunk transfer with per-chunk durability (bitmap persisted every 250 ms)
- [x] Resume after killed connection; same session reused; hash verified
- [x] Multi-recipient (4 concurrent + 1 added mid-transfer) verified
- [x] Pause/resume verified (progress frozen while paused, then completes)
- [x] Cancel one recipient without disturbing another
- [x] Folder structure preserved
- [x] 5 GiB memory gate: 65 MB peak RSS
- [x] Benchmarks recorded and reproducible
- [ ] Resume across a **receiver process restart** (implemented; only in-process restart simulated)
- [ ] Real Wi-Fi throughput (loopback only; no second host available)
- [ ] Tauri/UI wiring of events (Stage 5)

## Known limitations

- Pause granularity is one chunk (≤4 MiB default), so a pause may complete one in-flight chunk.
- Standard fallback cannot resume and buffers whole files.
- Manifest flush interval means a hard crash may lose up to 250 ms of chunk progress; data is
  re-sent and re-verified, never accepted unverified.
- Session directories are never garbage-collected yet.
