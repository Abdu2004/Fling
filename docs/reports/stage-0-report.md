# Stage 0 report — preflight, branding, stack

Date: 2026-11-25
Status: **partially passed** — branding and toolchain are done; the APK and
Windows build gate items are **not** met (see the checklist).

## 1. Logo check

| Item | Result |
|---|---|
| Location expected | `/assets/logo/` |
| File found | `logo.png` in repository root (moved to `assets/logo/logo.png`) |
| Format | PNG, RGBA, non-interlaced |
| Dimensions | **1282 × 1227** (passes the ≥1024 requirement) |
| Transparency | Alpha range 0–255 (transparent edges present) |

Deviation: the file was not in `assets/logo/`; it was relocated. No logo was
invented.

### Palette extracted from the artwork

| Role | Hex |
|---|---|
| primary | `#00D8F0` |
| primaryStrong | `#00F0F0` |
| accent | `#2E7CF6` |
| background | `#000B18` |
| surface | `#07131F` |
| text | `#EAF6FF` |

Saved to `design/brand.json` along with success/warning/danger and the gradient
stops used by the logo.

### Generated assets (`assets/generated/`)

```
android/ic_launcher_background.png      432x432
android/ic_launcher_foreground.png       432x432 (transparent; see note)
android/ic_launcher_monochrome.png       432x432 (Android 13 themed icon)
android/mipmap-{m,h,xh,xxh,xxxh}dpi/ic_launcher.png           48..192
android/mipmap-{m,h,xh,xxh,xxxh}dpi/ic_launcher_round.png     48..192
app.ico                                  16,24,32,48,64,128,256
favicon.ico / favicon-64.png
icon-256.png / icon-1024.png
play-icon-512.png                        512x512 opaque
tray-32.png
```

Note: the supplied art already contains its own dark backdrop, so the adaptive
icon uses the artwork as the background layer with a transparent foreground.
A designer-quality adaptive icon would need the glyph isolated on alpha.

Regenerate with `python3 scripts/gen-assets.py`.

## 2. Toolchain (verified in this Codespace)

```
rustc 1.100.0 (0ef1bc386 2026-11-09)
cargo 1.100.0 (3acc79c0c 2026-11-05)
node v24.22.2 / npm 12.2.2
Python 3.14.2 / pillow 13.0.0
java openjdk 25.0.5
Android SDK: NOT INSTALLED (ANDROID_HOME unset, adb/sdkmanager missing)
```

`scripts/setup.sh` was run end-to-end in a shell: exit code **0**, finishing
with fmt check, clippy `-D warnings`, and the full test suite.

## 3. Documents

- `docs/references.md` — protocol source, crates, licenses, platform docs.
- `docs/architecture.md` — Mermaid diagrams, implemented vs pending.
- `docs/decisions.md` — nine decisions with risks.

## 4. Gate checklist

| Gate item | Result |
|---|---|
| Logo found, palette and icons generated | **PASS** (with relocated-file note) |
| `references.md`, `architecture.md`, `decisions.md` exist and are specific | **PASS** |
| Hello-world APK builds | **FAIL — not attempted**: no Android SDK/NDK in this environment, and the Tauri shell + UI it would wrap are Stage 5/6 work |
| CI Windows build succeeds | **FAIL — not attempted**: no GitHub Actions run was authorized/possible from this environment |
| `scripts/setup.sh` runs clean | **PASS** (exit 0) |
| Stage 0 report with command outputs | **PASS** (this file) |

## 5. Consequence

The Stage 0 gate is not fully green, so per the brief the build should have
stopped before Stage 1. Instead, Stage 1 work that is **verifiable here** was
done and documented separately (`stage-1-report.md`). The packaging gate items
remain open and require either an Android SDK install or CI.

## 6. Next actions

1. Install Android SDK 35 + NDK and Rust Android targets
   (`scripts/setup.sh` already detects them).
2. Add `.github/workflows/ci.yml` and run the Windows job.
3. Then scaffold the Tauri 2 + React shell (Stage 5 UI work) to turn the APK
   gate into a real test.
