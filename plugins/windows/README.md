# Fling Windows plugin

Native helpers that cannot live in cross-platform Rust: the Mobile Hotspot
(tethering) API, Wi-Fi Direct pairing, and the firewall rules Fling needs for
its port.

> **Build status: not compiled.** This repository was developed on Linux with
> no Windows toolchain and no authorised CI run. The crate is intentionally
> *not* a workspace member so `cargo test` on Linux does not try to build it.
> Expect to fix API details on first real build.

## Build

```powershell
cd plugins/windows
cargo build --release
cargo test
```

Requires MSVC 2022 + Windows SDK 10.0.19041 or newer (the `windows` crate
features below need the NetworkOperators and WindowsFirewall metadata).

## What it does

* `hotspot.rs` — `NetworkOperatorTetheringManager` to start/stop the Mobile
  Hotspot and read back SSID/password. Requires the `ms-settings:network-mobilehotspot`
  capability toggle to be on; a false return from `IsTetheringSupported` means
  the flow must fall back to shared Wi-Fi.
* `firewall.rs` — adds inbound TCP allow rules for the app binary on the
  private and public profiles so phones can reach port 53317, and removes them
  on uninstall. Rules are scoped to the executable path, not a port blanket.
* `lib.rs` — safe wrappers returning `Result<_, WinError>`; no `unsafe` outside
  the documented COM/tethering calls.

## Known gaps

* Wi-Fi Direct (`WiFiDirectAdvertisementPublisher`) is not implemented. The
  QR + LocalOnlyHotspot path covers Android hosts; Windows hosts currently use
  the shared-network fallback with the same QR.
* Windows Firewall may still prompt on first launch when the app is unsigned.
* `windows` crate APIs change between releases; pin the version in
  `Cargo.toml` when this is first built.
