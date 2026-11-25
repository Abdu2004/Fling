# References

Everything Fling builds on, with what was used and under which license.
"Checked" dates are when the content was read during this build.

## Protocol and interoperability

| Source | URL | Used for | License | Checked |
|---|---|---|---|---|
| LocalSend Protocol v2.2 | https://github.com/localsend/protocol (README at `main`) | Normative wire format: multicast group/port, `register`, `prepare-upload`, `upload`, `cancel`, `info`, error HTTP codes, device enums | Repository has no `LICENSE` file at `main` (HTTP 404). Used as a **specification**, no code copied. | 2026-11-25 |
| LocalSend reference app | https://github.com/localsend/localsend | Behaviour cross-check (discovery defaults, fingerprint = SHA-256 of cert) | Apache-2.0 | 2026-11-25 |

Notes:
- Spec defaults used verbatim: multicast `224.0.0.167`, UDP/TCP port `53317`,
  protocol version string `"2.0"` in examples (we announce `"2.2"`).
- We did **not** vendor or copy LocalSend Dart code.
- Live interop with a real LocalSend client is **not yet verified** — see
  `docs/reports/stage-1-report.md`.

## Rust crates (implemented against their published docs)

| Crate | Version resolved | Role | License |
|---|---|---|---|
| tokio | 1.54 | async runtime, TCP/UDP | MIT |
| hyper | 1.13 | HTTP/1.1 framing (server + client) | MIT |
| hyper-util | 0.1.21 | Tokio I/O adapters, connection serving | MIT |
| axum | 0.8.9 | HTTP router and extractors | MIT |
| tower | 0.5 | middleware/service glue | MIT |
| tokio-rustls / rustls | 0.26.6 / 0.23.46 | TLS 1.2+1.3 | MIT / Apache-2.0 |
| rcgen | 0.13.2 | self-signed device certificates | MIT / Apache-2.0 |
| sha2 | 0.10.9 | SHA-256 fingerprints and file checksums | MIT / Apache-2.0 |
| serde / serde_json | 1.x | wire (de)serialization | MIT / Apache-2.0 |
| socket2 | 0.5.10 | SO_REUSEADDR/PORT, multicast joins | MIT / Apache-2.0 |
| uuid | 1.x | session/file IDs and tokens | MIT / Apache-2.0 |
| rand | 0.8.8 | friendly alias generation | MIT / Apache-2.0 |
| thiserror | 2.x | typed errors | MIT / Apache-2.0 |
| tracing / tracing-subscriber | 0.3 | structured logs | MIT |
| clap | 4.x | CLI harness (dev-dependency) | MIT / Apache-2.0 |
| tempfile | 3.x | test isolation (dev-dependency) | MIT / Apache-2.0 |

Full transitive set is pinned in `Cargo.lock`; verify licenses with
`cargo deny`/`cargo license` when CI is added.

## Platform documentation (for later stages)

| Topic | Document | Status |
|---|---|---|
| Tauri 2 mobile | https://v2.tauri.app/develop/ | Not yet applied (Stage 5/6) |
| Android `LocalOnlyHotspot` | https://developer.android.com/reference/android/net/wifi/WifiManager#startLocalOnlyHotspot | Not yet applied (Stage 3) |
| Android `WifiNetworkSpecifier` | https://developer.android.com/reference/android/net/wifi/WifiNetworkSpecifier | Not yet applied (Stage 3) |
| Android MediaStore | https://developer.android.com/training/data-storage/shared/media | Not yet applied (Stage 4) |
| Windows `NetworkOperatorTetheringManager` | https://learn.microsoft.com/uwp/api/windows.networking.networkoperators.networkoperatortetheringmanager | Not yet applied (Stage 3) |

These are listed because Stage 0 asks for them; they have **not** been read in
depth yet and nothing in the current code depends on them. They will be marked
"checked" with a date when the corresponding stage is implemented.

## Branding

- Logo supplied by the project owner at `assets/logo/logo.png` (1282×1227 RGBA).
- Palette derived programmatically by `scripts/gen-assets.py` (see
  `design/brand.json`).
