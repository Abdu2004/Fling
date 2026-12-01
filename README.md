# Fling

Fast, private, offline file sharing between Windows and Android. No accounts,
no servers, no ads, no tracking — devices talk directly.

> **Status: early.** The protocol/transfer core (Stages 1–4), the shared React
> UI (Stage 5), a Linux desktop shell (Stage 6) and an Android test APK are
> built. Windows packaging, native hotspot verification and real two-device
> testing through the shell are not done. See `docs/reports/` for what is
> verified and what is not.

## Download and install

Test builds are published on the [latest GitHub release](https://github.com/Abdu2004/Fling/releases/latest).
The repository is private, so sign in to GitHub before downloading.

| Platform | Download | Requirements |
|---|---|---|
| Linux desktop | [Fling_0.1.0_amd64.deb](https://github.com/Abdu2004/Fling/releases/latest/download/Fling_0.1.0_amd64.deb) | amd64 Linux, WebKitGTK 4.1 |
| Android | [fling-android-arm64-test.apk](https://github.com/Abdu2004/Fling/releases/latest/download/fling-android-arm64-test.apk) | Android 7+, ARM64 phone |

Or download both with the GitHub CLI:

```bash
gh release download -R Abdu2004/Fling
```

Install the Linux build:

```bash
sudo apt install ./Fling_0.1.0_amd64.deb
fling
```

Install the Android build over USB (enable Developer options and USB debugging):

```bash
adb install -r ./fling-android-arm64-test.apk
```

The Linux build is a debug build. The APK is a release-mode build signed with
the debug key (so it installs over earlier test builds), 19 MB, ARM64-only.
On Android, open **Send → Scan QR** and point the camera at the other device's
Receive code. Fling asks for camera access the first time — if the prompt never
appeared, allow Camera under **Settings → Apps → Fling → Permissions**. The
system file picker copies the selected file into Fling's cache so Android's
`content://` files can be sent.

Nearby devices are found on the local network without an internet connection.
Both devices must be on the same Wi-Fi or on one device's hotspot; Fling
announces itself over multicast *and* broadcast so discovery also works on
phones that filter multicast traffic.

## What works today

- LocalSend **protocol v2.2** core in Rust:
  - multicast discovery (224.0.0.167:53317) and `register`
  - `prepare-upload` with accept/decline for unknown devices
  - streaming `upload` with size limits, SHA-256 verification, path sanitization
  - `cancel`, `info`
- Self-signed TLS identity; **certificate fingerprint** is the device identity,
  pinned by senders
- Typed events for a future UI: device found, upload requested, progress,
  file received, session finished
- Shared React UI for Windows and Android: home, send, receive (QR), live
  transfers, history, folder sync and settings
- Tauri 2 desktop shell running the real core: discovery, transfers, incoming
  requests, history and settings, with a Linux debug installer
- CLI harness for two-machine testing

## Quick start (core)

```bash
./scripts/setup.sh                 # installs Rust, checks the toolchain
cargo test --all-targets
cargo clippy --all-targets -- -D warnings

# terminal 1 — receiver
cargo run -p fling-core --example cli -- serve --alias MyPC --auto-accept

# terminal 2 — find devices and send
cargo run -p fling-core --example cli -- discover
cargo run -p fling-core --example cli -- send \
  --ip 192.168.1.20 --fingerprint <peer-fp> ./some-file.zip
```

Received files land in `.fling-<port>/downloads/<session-id>/`.

## Quick start (UI)

```bash
cd apps/ui
npm install
npm run dev        # http://localhost:1420
npm test           # 25 Vitest/Testing Library tests
npm run build      # typecheck + production bundle (no demo data)
```

`vite dev` uses an in-memory simulator for discovery, transfers and sample
files. Release bundles replace it with an empty stub and only run inside Tauri;
demo devices/files are never shipped. File bytes never cross the JS boundary
either way.

## Desktop (Tauri)

Linux prerequisites: `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev
libjavascriptcoregtk-4.1-dev libxdo-dev librsvg2-dev patchelf`.

```bash
cd apps/ui && npm install
cd ../tauri/src-tauri
npx --yes @tauri-apps/cli@^2 dev
npx --yes @tauri-apps/cli@^2 build --debug --bundles deb
```

App data (identity, settings, history) lives in the platform app-data folder.
Windows bundles are not built yet.

### Android (APK)

Requires JDK 17+, Android SDK 35+, NDK 27 and the Rust `aarch64-linux-android`
target.

The Android project lives in `apps/tauri/src-tauri/gen/android` and is **tracked
in git**. There are no manual Gradle edits to make: the bundled ML Kit barcode
dependency, the debug-key release signing config, the `CAMERA` /
`CHANGE_WIFI_MULTICAST_STATE` permissions and the `WifiManager.MulticastLock`
all live there. Losing them from a clean checkout is what shipped release APKs
that crashed with `NoClassDefFoundError` when the scanner opened, and phones
that could send but never receive discovery announcements.

A fresh clone already has the tracked project, but the glue files Tauri derives
from `tauri.conf.json` (`app/tauri.properties`, `app/tauri.build.gradle.kts`,
`app/src/main/assets/tauri.conf.json`, the webview bridge under
`app/src/main/java/.../generated/`) are regenerated, so run `android init` once
and then re-apply the tracked edits:

```bash
cd apps/tauri
npx --yes @tauri-apps/cli@^2 android init --ci
cd ../..
```

`android init` rewrites the folder, so always re-apply and verify the edits
before building:

```bash
scripts/patch-android.sh          # idempotent; fails if ML Kit is missing from
                                  # arm64ReleaseRuntimeClasspath
scripts/patch-android.sh --no-verify   # patch only, skip the Gradle check
```

CI runs the same script (`.github/workflows/android.yml`) and asserts the
resolved release dependencies contain `com.google.mlkit:barcode-scanning`.

QR scanning needs the barcode model bundled, otherwise it only works where
Google Play services can download the model. The model comes from
`com.google.mlkit:barcode-scanning`; the `BarcodeScanner` API classes come from
its `play-services-mlkit-barcode-scanning` dependency. Do not exclude either
one — removing the Play-Services artifact compiles but crashes with
`NoClassDefFoundError` when scanning starts. `app/proguard-rules.pro` keeps the
ML Kit, Play-Services barcode and CameraX classes so a minified build keeps
working.

Tauri decides dev vs. production **only** from the `custom-protocol` Cargo
feature, not from the Cargo profile (`tauri/build.rs`: `let dev = !custom_protocol;`).
Without it even a `--release` binary reports `cargo:dev=true`, embeds no
frontend assets, and loads `http://localhost:1420` — the white screen with
`Failed to request http://localhost:1420`. So `apps/tauri/src-tauri/Cargo.toml`
needs the forwarding feature and every production build must enable it:

```toml
[features]
custom-protocol = ["tauri/custom-protocol"]
```

The test APK is signed with the debug key so it installs over earlier test
builds (`signingConfig = signingConfigs.getByName("debug")` in the tracked
`release` build type).

The simplest build uses the Tauri CLI, which enables `custom-protocol` and
produces the APK in one step:

```bash
cd apps/tauri
npx --yes @tauri-apps/cli@^2 android build --apk --target aarch64
# src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk
```

Or build each step by hand (useful when the Rust rebuild must be skipped):

```bash
rustup target add aarch64-linux-android
./scripts/patch-android.sh
cargo build --release --target aarch64-linux-android -p fling-desktop --lib \
  --features custom-protocol
cp target/aarch64-linux-android/release/libfling_desktop_lib.so \
  apps/tauri/src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a/
cd apps/tauri/src-tauri/gen/android
FLING_SKIP_RUST_BUILD=1 ./gradlew assembleRelease
# app/build/outputs/apk/arm64/release/app-arm64-release.apk
```

Logcat crashes of the Rust side are tagged `Fling` (a panic hook and
`android_logger` are installed at startup):

```bash
adb logcat -s Fling:V RustStdout:V chromium:V
```

The release profile strips symbols and the ARM64 APK is ~19 MB instead of
251 MB for a universal debug build. Confirm the result is not a dev build by
checking `strings app/build/intermediates/.../libfling_desktop_lib.so | grep "index-"`
for the bundled JS asset, or by inspecting `cargo:dev=false` in
`target/aarch64-linux-android/release/build/tauri/*/run/stdout`.

The Gradle wrapper invokes the tracked `apps/tauri` npm `tauri` script. On a
low-memory host, lower `org.gradle.jvmargs` and set `org.gradle.daemon=false`
and `org.gradle.workers.max=1` in `gen/android/gradle.properties`.

### Local build outputs

Builds are also written to `artifacts/` (git-ignored):

- `Fling_0.1.0_amd64.deb` — Linux debug installer
- `fling-android-arm64-test.apk` — Android 7+ ARM64 test APK (release mode)

The same files are attached to the GitHub release above for download.

## Repository layout

```
core/                 Rust workspace crate (protocol, discovery, transfer)
apps/ui/              shared React UI (built; real bridge inside Tauri)
apps/tauri/           Tauri desktop shell + packaging (built and booted)
plugins/              Android (Kotlin) and Windows native pieces (not built yet)
assets/logo/          source logo
assets/generated/     generated icons (Windows ico, Android mipmaps, favicons)
design/brand.json     palette and tokens
docs/                 architecture, decisions, references, stage reports
scripts/              setup.sh, gen-assets.py
```

## Security model

- TLS 1.2/1.3 with a per-device self-signed certificate.
- Peers are identified by the SHA-256 fingerprint of that certificate.
- Unknown devices must be accepted; a decline is final (HTTP 403).
- Incoming filenames are sanitized to basenames; no path traversal.
- Declared sizes and checksums are enforced; bad data is deleted.
- Keys are stored with `0600` permissions; no telemetry or external calls.

## Documentation

- `docs/architecture.md` — diagrams and data flow
- `docs/decisions.md` — stack choices and risks
- `docs/references.md` — protocol and crates, with licenses
- `docs/reports/stage-0-report.md` … `stage-6-report.md` — evidence and gaps

## License

MIT — see `LICENSE`. Privacy statement: `PRIVACY.md`.
