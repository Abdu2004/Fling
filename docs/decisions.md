# Decisions

Format: decision → reason → risk.

## D1. Rust core, Tauri 2 + React shell (accepted, from the brief)
The core is a plain library (`fling-core`) with no UI dependency, so it can be
tested headless and reused by both targets.
**Risk:** Tauri 2 Android maturity varies by OEM; plugin work is deferred to
Stages 3–6.

## D2. Use `hyper` + `axum`, not a full framework stack
`axum` gives routing/extractors; `hyper` directly serves the TLS stream so we
control the certificate and the accept loop. This avoids requiring
`axum-server` (extra dependency) and keeps one TLS stack.
**Risk:** slightly more glue code (`TowerToHyperService`, `TokioIo`).

## D3. Fingerprint pinning instead of a CA trust store
LocalSend trusts a peer by its self-signed certificate hash (spec §2). We accept
any certificate at the TLS layer (rustls `dangerous` verifier) and then compare
SHA-256 of the presented certificate with the pinned value.
**Risk:** a bug in the post-handshake check would silently disable identity.
Mitigation: the check is a single function with direct unit tests, and it is
called for every HTTPS request in `client.rs`.
**Alternative rejected:** bundling per-device CAs, which would require cert
rotation and an OS trust-store install on Windows — too invasive.

## D4. SHA-256 for files, not BLAKE3 (for now)
The LocalSend wire format carries `sha256`, so interoperability requires it.
BLAKE3 would be faster but cannot be advertised to reference peers.
**Revisit in Stage 2:** use SHA-256 on the wire and optionally BLAKE3 for the
private fast-mode resume manifest.

## D5. Separate discovery port from HTTP port
Multiple nodes on one host (tests, CLI) must share the multicast port while
each runs its HTTP server on a different port. `NodeConfig::discovery_port`
holds the shared port; `NodeConfig::port` is local.
**Risk:** on real networks all devices must agree on `53317`; it is configurable.

## D6. Accept flow as an event + oneshot, not a callback trait
`Node::begin_session` emits `NodeEvent::UploadRequested` and awaits a oneshot
with a timeout. This maps directly onto a Tauri event + command pair and keeps
the core UI-agnostic.
**Risk:** a UI that never answers stalls the request until
`accept_timeout` (default 45 s), then returns 403 — acceptable and tested.

## D7. Single-stream upload first
Stage 1 implements the spec's `upload` endpoint faithfully with streaming to
disk. Parallel chunks, resume manifests, and multi-recipient sessions are
Stage 2, where they can be designed against the benchmark rather than guessed.

## D8. No `unsafe`
An early draft mutated session state through a raw pointer to avoid a lock.
That was replaced with `Mutex<HashMap<..>>` inside `Session`; the crate now
contains no `unsafe` blocks.

## D9. Logo location
The brief expects `/assets/logo/`. The supplied `logo.png` was in the repository
root; it was moved to `assets/logo/logo.png` and recorded here rather than
stopping the build.
