#!/usr/bin/env bash
# Reproducible dev environment for Fling.
# Safe to re-run. Verifies the toolchain and reports what is missing.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

green() { printf '\033[32m%s\033[0m\n' "$*"; }
warn()  { printf '\033[33m%s\033[0m\n' "$*"; }
fail()  { printf '\033[31m%s\033[0m\n' "$*"; }

missing=0

# --- Rust -------------------------------------------------------------------
if ! command -v cargo >/dev/null 2>&1; then
  warn "Rust not found; installing via rustup (stable, minimal)"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain stable
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
rustc --version
cargo --version
rustup component add rustfmt clippy >/dev/null 2>&1 || warn "could not add rustfmt/clippy"
green "Rust toolchain ready"

# --- Node -------------------------------------------------------------------
if ! command -v node >/dev/null 2>&1; then
  fail "Node.js is required (>= 20). Install it and re-run."
  missing=1
else
  node --version
  npm --version
fi

# --- Python (asset generation) ---------------------------------------------
if ! python3 -c "import PIL" >/dev/null 2>&1; then
  warn "Installing Pillow for scripts/gen-assets.py"
  python3 -m pip install --quiet pillow || warn "Pillow install failed (icon generation only)"
fi

# --- Android (optional; required for APK builds) ----------------------------
if [ -n "${ANDROID_HOME:-}" ] && [ -d "${ANDROID_HOME}" ]; then
  green "Android SDK found at $ANDROID_HOME"
else
  warn "Android SDK not found: set ANDROID_HOME for APK builds (not needed for core tests)"
fi
if [ -n "${NDK_HOME:-}" ]; then green "Android NDK found at $NDK_HOME"; else warn "ANDROID NDK_HOME not set"; fi
command -v adb >/dev/null 2>&1 && adb version | head -1 || warn "adb not on PATH"

# --- Generate brand assets --------------------------------------------------
if python3 -c "import PIL" >/dev/null 2>&1; then
  python3 scripts/gen-assets.py >/dev/null && green "Brand assets generated"
fi

# --- Build & test core ------------------------------------------------------
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets

green "Setup complete."
exit "$missing"
