#!/usr/bin/env bash
# Loopback benchmark suite for the Stage 2 transfer engine.
# Numbers measure the engine on this host, not Wi-Fi throughput.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --example bench
BENCH=./target/release/examples/bench

run() {
    echo "### $*"
    "$BENCH" "$@"
    rm -rf /tmp/fling-bench-*
}

run --size-mb 256 --parallel 1
run --size-mb 256 --parallel 4
run --size-mb 1024 --mode fast
run --size-mb 1024 --mode standard
run --files 1000 --size-mb 64 --mode fast
run --size-mb 1024 --receivers 4 --mode fast
run --size-mb 5120 --mode fast
