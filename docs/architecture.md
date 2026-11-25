# Fling architecture

Scope of this document: the design as a whole, and what exists today.
The **core** is implemented through Stage 4 (transfer engine, QR/connection
flow, sync planning, history and settings). The shared **UI** is built (Stage
5) and runs against the real core inside a Linux **Tauri desktop shell**
(Stage 6). Windows and Android packaging are still missing; native hotspot
code exists as reviewed but uncompiled scaffolds in `plugins/android` and
`plugins/windows`.

## Layers

```mermaid
flowchart TB
  subgraph UI["UI layer (built, mock bridge)"]
    React["React + TS + Vite + Tailwind<br/>shared Windows/Android"]
    Store["Zustand stores"]
    Bridge["FlingBridge + MockBridge"]
    React --> Store
    Store --> Bridge
  end

  subgraph Shell["Tauri 2 shell (Linux desktop built)"]
    Commands["Typed commands + event bridge"]
    PluginsA["Kotlin plugins<br/>MediaStore, hotspot, share sheet"]
    PluginsW["Windows plugins<br/>tethering, tray, context menu"]
  end

  subgraph Core["fling-core (Rust, implemented)"]
    Model["model.rs<br/>LocalSend v2 wire types"]
    Crypto["crypto.rs<br/>cert, fingerprint, TLS configs"]
    Disc["discovery.rs<br/>multicast UDP + subnet probe"]
    Server["server.rs<br/>HTTPS API"]
    Client["client.rs<br/>pinned-TLS client"]
    Node["node.rs<br/>sessions, accept flow, events"]
    Transfer["transfer.rs + chunk.rs<br/>parallel chunks, resume, orchestrator"]
    Ext["ext_server.rs<br/>Fling fast-mode API"]
    Connect["qr.rs + connection.rs<br/>QR descriptor, hotspot state machine"]
    Device["sync.rs · history.rs · settings.rs<br/>Stage 4 device features"]
    Node --> Transfer
    Transfer --> Ext
    Ext --> Server
    Connect --> Node
    Device --> Node
    Model --> Server
    Model --> Client
    Crypto --> Server
    Crypto --> Client
    Disc --> Node
    Node --> Server
  end

  Bridge -.->|Tauri IPC, built| Commands
  Commands --> Node
  PluginsA -.-> Commands
  PluginsW -.-> Commands
```

**Invariant:** file bytes never cross the JS bridge. The UI passes paths or
content URIs; `fling-core` opens and streams the bytes itself.

## Discovery and registration flow (implemented)

```mermaid
sequenceDiagram
  participant A as Node A
  participant M as Multicast group
  participant B as Node B
  A->>M: announcement (announce=true, fingerprint, port)
  M->>B: announcement
  B->>A: POST /api/localsend/v2/register (B's info)
  A-->>B: 200 + A's info (or 204 when fingerprint is self)
  Note over A,B: Both sides now hold DeviceInfo; Fling peers show fast=true
```

Self-discovery is prevented by comparing fingerprints (spec §2). A reference
LocalSend peer replies over HTTP if it can, otherwise over multicast with
`announce: false`; `Discovery::reply` covers the latter.

## Upload flow (implemented, single-stream)

```mermaid
sequenceDiagram
  participant S as Sender
  participant R as Receiver
  S->>R: POST /prepare-upload {info, files[{id,fileName,size,sha256}]}
  R->>R: validate names, session cap
  alt unknown device
    R-->>UI: NodeEvent::UploadRequested
    UI->>R: Node::respond(id, accept)
  end
  R-->>S: {sessionId, files: {id: token}} | 403
  S->>R: POST /upload?sessionId&fileId&token (binary body)
  R->>R: sanitize name, stream to disk, SHA-256
  R-->>S: 200 | 422 checksum | 403 token
  S->>R: POST /cancel?sessionId (on abort)
```

### Security decisions in code
- Certificate fingerprint (SHA-256 of DER) is device identity; the client
  pins it after the TLS handshake (`crypto::verify_peer_fingerprint`).
- Unknown peers require an explicit accept; declines map to HTTP 403.
- Peer filenames are reduced to safe basenames before any filesystem access
  (`util::sanitize_filename`), plus collision-safe naming.
- Received bytes may not exceed the declared size; checksum mismatch deletes
  the partial file and returns 422.
- Identity keys are written mode `0600`.

## Fast mode (Stage 2, implemented)

When both peers advertise Fling capability, files travel over
`/api/fling/v1/*` instead of the standard upload endpoint: chunked, parallel,
resumable, and checksum-verified per file. A standard LocalSend peer simply
uses `POST /upload`; the orchestrator picks the path per peer.

Resume state lives on both sides (`<download>/<session>/manifest.json` and
`<data>/outgoing/<key>.json`, mode 0600) so either process can restart. Chunk
bitmaps are flushed at most every 250 ms, forced at session end.

## Connection flow (Stage 3, implemented)

```mermaid
stateDiagram-v2
  [*] --> Idle
  Idle --> StartingHotspot: start(descriptor, supported)
  Idle --> SameWifiFallback: start(descriptor, not supported)
  StartingHotspot --> WaitingForPeers: hotspot_ready
  StartingHotspot --> SameWifiFallback: hotspot_failed
  WaitingForPeers --> PeerJoined: peer_joined
  PeerJoined --> WaitingForPeers: last peer_left (window restarts)
  WaitingForPeers --> SameWifiFallback: join timeout
  WaitingForPeers --> SameWifiFallback: give_up
```

QR payloads are `fling://connect/<base64url(json)>.<tag>`, where the tag is
`sha256("fling-qr-v1:" || json)[..16]`. The tag catches corruption and casual
edits; authenticity comes from the TLS fingerprint inside the payload, which
the client pins. Expiry is checked by the scanning device. The join token is
carried but **not yet enforced** by the host server.

## Device features (Stage 4, implemented in core)

* `sync.rs` — scan a folder, apply ignore rules, diff against a remote index,
  produce a plan with Skip/Overwrite/Rename conflict handling and a metered
  gate. One-way and non-destructive: nothing is deleted.
* `history.rs` — SQLite metadata (no file contents, no paths), newest-first
  listing, filename search, per-direction completed-byte totals, retention
  pruning.
* `settings.rs` — JSON at `<data_dir>/settings.json`, atomic write, mode 0600,
  validation, corrupt files quarantined as `.json.corrupt`.

The Tauri/UI layer still has to call these; see the Stage 4 report for the
remaining wiring.

## Not built yet (tracked per stage)

| Area | Stage |
|---|---|
| ~~Parallel chunked uploads, resume manifests, multi-recipient orchestrator~~ | 2 (built) |
| ~~Hotspot / QR / Wi-Fi-specifier join~~ | 3 (core built, native code uncompiled) |
| ~~Media + app indexing, folder sync, history DB, share sheet~~ | 4 (core built, native code uncompiled) |
| ~~Design system, screens~~ | 5 (built; Storybook/Playwright not done) |
| ~~Tauri integration~~, installers, CI release artifacts | 6 (Linux desktop + debug .deb; Windows/Android/CI unverified) |
