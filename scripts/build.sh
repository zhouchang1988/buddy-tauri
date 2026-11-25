#!/bin/bash
# Build the app bundle, then remove build intermediates and keep only the products.
#
# Usage: bash scripts/build.sh [tauri build options...]
#   e.g. bash scripts/build.sh --target universal-apple-darwin
#
# All arguments are forwarded to `tauri build`. After a successful build,
# `scripts/clean.sh --yes` runs with its default scope (release binaries,
# Buddy.app and the final .dmg are kept). A failed build leaves everything in
# place for debugging. If clean.sh refuses (e.g. another build is running),
# the build is still reported as successful and nothing is deleted.
#
# Set BUDDY_KEEP_BUILD_CACHE=1 to skip the cleanup.

set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"
TAURI="$ROOT/node_modules/.bin/tauri"

if [ ! -x "$TAURI" ]; then
  echo "build: $TAURI not found, run pnpm install first" >&2
  exit 1
fi

cd "$ROOT" || exit 1

"$TAURI" build "$@"
status=$?
if [ "$status" -ne 0 ]; then
  echo "build: tauri build failed (exit $status), build intermediates kept for debugging" >&2
  exit "$status"
fi

if [ "${BUDDY_KEEP_BUILD_CACHE:-}" = 1 ]; then
  echo "build: BUDDY_KEEP_BUILD_CACHE=1, skipping cleanup"
  exit 0
fi

echo "build: tauri build succeeded, cleaning build intermediates"
if ! bash "$ROOT/scripts/clean.sh" --yes; then
  echo "" >&2
  echo "build: WARNING: the build SUCCEEDED, but cleanup was refused by scripts/clean.sh" >&2
  echo "build: WARNING: nothing was deleted; resolve the reason above and run 'pnpm clean --yes'" >&2
fi
exit 0
