# Stage 1 report — protocol core, discovery, security

Date: 2026-11-25
Crate: `core/` (`fling-core` 0.1.0)
Status: **core gate passed for everything testable headless**; live interop with
the reference LocalSend app is **not verified** (needs a real client).

## What was built

| Module | Contents |
|---|---|
| `model.rs` | LocalSend v2 wire types: `DeviceInfo`, `FileDto`, `PrepareUploadRequest/Response`, `InfoResponse`, enums, Fling capability block |
| `crypto.rs` | rcgen self-signed cert, persisted identity, SHA-256 fingerprint, rustls server/client configs, post-handshake fingerprint pinning |
| `discovery.rs` | multicast 224.0.0.167 listener/announcer with SO_REUSEPORT, unicast reply, /24 subnet probe list |
| `server.rs` | HTTPS `register`, `info`, `prepare-upload`, `upload`, `cancel`; streaming to disk; size + checksum enforcement |
| `client.rs` | pinned-TLS client for all endpoints + `send_file` convenience path |
| `node.rs` | sessions, per-file tokens, accept/decline event flow, stale-session pruning |
| `config.rs` / `util.rs` / `error.rs` | config builders, filename sanitization, typed errors mapped to spec HTTP codes |
| `examples/cli.rs` | `serve`, `discover`, `send` harness |

Not in this stage: parallel chunks, resume, multi-recipient orchestration
(Stage 2), UI (Stage 5), Tauri shell (Stage 6).

## Evidence

### Tests

`cargo test --all-targets`:

```
running 29 tests
test model::tests::device_info_matches_spec_field_names ... ok
test model::tests::parses_reference_localsend_announcement ... ok
test model::tests::unknown_device_type_and_extra_fields_are_tolerated ... ok
test model::tests::prepare_upload_round_trip ... ok
test model::tests::file_dto_accepts_minimal_body ... ok
test crypto::tests::generated_identity_has_stable_fingerprint ... ok
test crypto::tests::identity_persists_and_reloads_same_fingerprint ... ok
test crypto::tests::fingerprint_verification_rejects_wrong_certificate ... ok
test crypto::tests::sha256_matches_known_vector ... ok
test crypto::tests::private_key_file_is_not_world_readable ... ok
test error::tests::status_codes_follow_spec ... ok
test error::tests::messages_are_human_readable ... ok
test util::tests::rejects_traversal_and_separators ... ok
test util::tests::rejects_control_characters_and_nul ... ok
test util::tests::neutralises_windows_reserved_names ... ok
test util::tests::unique_path_avoids_existing_files ... ok
test discovery::tests::announcement_round_trips_between_two_sockets ... ok
test discovery::tests::subnet_targets_exclude_self_and_network_addresses ... ok
test node::tests::unknown_device_emits_request_and_can_be_accepted ... ok
test node::tests::declining_returns_forbidden ... ok
test node::tests::trusted_device_skips_prompt ... ok
... 29 passed; 0 failed

running 6 tests   (tests/loopback.rs, real HTTPS servers)
test two_nodes_transfer_a_file_with_matching_hash ... ok
test unknown_device_requires_accept_and_emits_event ... ok
test fingerprint_pin_mismatch_blocks_transfer ... ok
test checksum_mismatch_is_rejected_with_422 ... ok
test register_round_trip_returns_peer_info ... ok
test filename_traversal_is_rejected_before_acceptance ... ok
... 6 passed; 0 failed
```

### Lint / format

```
cargo clippy --all-targets -- -D warnings   -> exit 0
cargo fmt --check                            -> exit 0
```

### Discovery between two separate processes (multicast loopback)

Two `cli serve` processes with different HTTP ports and identities:

```
=== ALPHA ===
node 'Alpha' fingerprint 8e36fa56...8546e listening on https://0.0.0.0:54546
peer: Bravo (0.0.0.0:54547) fp=9f4ce747...547e fast=true
registered with Bravo (9f4ce747...547e)

=== BRAVO ===
node 'Bravo' fingerprint 9f4ce747...547e listening on https://0.0.0.0:54547
peer: Alpha (0.0.0.0:54546) fp=8e36fa56...546e fast=true
registered with Alpha (8e36fa56...546e)
```

(Captured before a fix that now reports the real peer IP instead of 0.0.0.0;
the address is taken from the accept loop.)

### 5 MiB transfer with pinned fingerprint

```
source  3d6ff3a0103220d9b2ccb22546b162c4afddadaf422142f70bfec7f836cda3b2  payload.bin
pinned fingerprint: d2d5b34087d245b2e75c600ab5037d1fd1e1cdac6cc60d44480a6145058e2b66
sent payload.bin (5242880 bytes) session 8e00804f-...

receiver log:
received ".../payload.bin"
event: FileProgress { received: 5242880, total: 5242880 }
session finished (1 files)

received 3d6ff3a0103220d9b2ccb22546b162c4afddadaf422142f70bfec7f836cda3b2  .../payload.bin
```

Hashes match.

## Gate checklist

| Gate item | Result |
|---|---|
| Unit tests for each endpoint and message serialization vs spec examples | **PASS** — model tests parse the README's exact announcement; endpoints covered by loopback integration tests |
| Two nodes on loopback discover each other and transfer a file; hashes match | **PASS** — separate processes, multicast discovery, 5 MiB transfer, SHA-256 equal |
| Interop with reference LocalSend implementation | **NOT VERIFIED** — no LocalSend client/device available. Mitigation: spec-conformance tests written from the v2.2 README (including exact sample payloads). A manual interop check is required — steps below |
| TLS on, fingerprint verified, unknown device triggers accept/decline | **PASS** — TLS everywhere; pin mismatch test fails closed; accept/decline event test returns 403 on decline |
| `cargo clippy -- -D warnings` and `cargo fmt --check` pass | **PASS** |

### Manual interop check (needs a real device)

1. On a phone, install the official LocalSend app; note its IP.
2. On this machine: `cargo run -p fling-core --example cli -- serve --alias FlingPC --auto-accept`
3. Send a photo from LocalSend to "FlingPC"; expect it under
   `.fling-53317/downloads/<session>/`.
4. Reverse: `cargo run -p fling-core --example cli -- discover` to find the phone,
   then `send --ip <phone-ip> --fingerprint <phone fingerprint>`.
5. Record whether the reference app accepts our `version: "2.2"` and the extra
   `fling` capability key.

## Known limitations

- Uploads are single-stream and fully buffered by the sender in the CLI path;
  the server streams to disk. Stage 2 replaces this with chunked parallel
  streams and resume.
- `prepare-upload` `pin` query is parsed but not enforced (no PIN setting yet).
- The reverse Download API (§5) is not implemented.
- No persistence of transfer history yet (Stage 4).
- `discover` CLI binds port 53317, so it must not run at the same time as a
  `serve` on the default port in the same machine namespace — it will, because
  of SO_REUSEPORT, but both receive all announcements.

## Next stage

Stage 2: chunked parallel transfer engine, resume manifests, multi-recipient
orchestrator, per-session state machine, benchmark harness.
Blocked on the Stage 0 packaging gate (APK/Windows CI) for shipping, not for
core development.
