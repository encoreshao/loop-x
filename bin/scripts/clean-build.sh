#!/usr/bin/env bash
set -euo pipefail

# Removes LoopX's own debug and test build output (old test binaries, incremental caches): it grows
# by gigabytes a day. Keeps the third-party libraries and target/release, so the next build stays
# quick. Waits for a running cargo build. `build_loopx_app.sh --install` runs it after installing.
#
#   bin/scripts/clean-build.sh

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
export PATH="$PATH:$HOME/.cargo/bin"

echo "==> removing old debug and test builds"
"${CARGO:-cargo}" clean --profile dev -p loopx -p loopx-core -p loopx-server ||
  echo "warning: could not clean the old debug and test builds" >&2
