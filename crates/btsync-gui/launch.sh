#!/usr/bin/env bash
# Launch btsync-gui under pkexec so it runs as root (needed to read
# /var/lib/bluetooth, which is 0700 root:root). Env vars are preserved
# explicitly because pkexec, like sudo, scrubs the environment.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

BIN="$REPO_ROOT/target/debug/btsync-gui"
if [[ ! -x "$BIN" ]]; then
  BIN="$REPO_ROOT/target/release/btsync-gui"
fi
if [[ ! -x "$BIN" ]]; then
  echo "error: btsync-gui binary not found. Build first: cargo build -p btsync-gui" >&2
  exit 1
fi

exec pkexec env \
  DISPLAY="${DISPLAY:-}" \
  WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}" \
  XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-}" \
  XAUTHORITY="${XAUTHORITY:-}" \
  LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}" \
  WEBKIT_DISABLE_DMABUF_RENDERER=1 \
  WEBKIT_DISABLE_COMPOSITING_MODE=1 \
  "$BIN"
