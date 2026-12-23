#!/usr/bin/env bash
# Both the download ZIP and the extracted files carry the same build ID.
set -euo pipefail
shopt -s nullglob
: "${ARTIFACT:?missing CI build name}"
out=dist-ci-tauri
mkdir -p "$out"

stage_one() {
  local suffix="$1"
  shift
  if [[ $# -ne 1 || ! -s "$1" ]]; then
    echo "Expected one nonempty $suffix for $ARTIFACT, got $# candidate(s)" >&2
    exit 1
  fi
  cp "$1" "$out/$ARTIFACT$suffix"
}

case "$RUNNER_OS" in
  Windows)
    stage_one -setup.exe src-tauri/target/release/bundle/nsis/*-setup.exe
    stage_one -portable.exe src-tauri/target/release/imagine-plus.exe
    ;;
  Linux)
    stage_one .deb src-tauri/target/release/bundle/deb/*.deb
    ;;
  macOS)
    release="src-tauri/target/${RUST_TARGET:?missing macOS target}/release"
    bash .github/scripts/verify-macos-sdk.sh "$release/imagine-plus"
    stage_one .dmg "$release"/bundle/dmg/*.dmg
    ;;
  *)
    echo "Unsupported runner: $RUNNER_OS" >&2
    exit 1
    ;;
esac
