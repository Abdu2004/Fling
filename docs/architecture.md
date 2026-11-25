# Fling architecture

Scope of this document: the design as a whole, and what exists today.
Only the **core** (Stage 1) is implemented so far.

## Layers

```mermaid
flowchart TB
  subgraph UI["UI layer (not built yet)"]
    React["React + TS + Vite + Tailwind<br/>shared Windows/Android"]
    Store["Zustand stores"]
    React --> Store
  end

  subgraph Shell["Tauri 2 shell (not built yet)"]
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
    Model --> Server
    Model --> Client
    Crypto --> Server
    Crypto --> Client
    Disc --> Node
    Node --> Server
  end

  Store -.->|Tauri IPC| Commands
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

## Not built yet (tracked per stage)

| Area | Stage |
|---|---|
| Parallel chunked uploads, resume manifests, multi-recipient orchestrator | 2 |
| Hotspot / QR / Wi-Fi-specifier join | 3 |
| Media + app indexing, folder sync, history DB, share sheet | 4 |
| Design system, Storybook, screens, Playwright | 5 |
| Tauri integration, installers, CI release artifacts | 6 |
