#!/bin/bash
set -euo pipefail

build_info=$(xcrun vtool -show-build "$1")
echo "$build_info"
linked_sdk=$(awk '$1 == "sdk" { print $2 }' <<< "$build_info")
expected_sdk=$(xcrun --sdk macosx --show-sdk-version)
if [[ "$linked_sdk" != "$expected_sdk" ]]; then
  echo "Expected the macOS executable to link against SDK $expected_sdk, found '$linked_sdk'" >&2
  exit 1
fi
