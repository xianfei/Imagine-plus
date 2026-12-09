#!/bin/bash
set -euo pipefail

export DEVELOPER_DIR=/Applications/Xcode_27.2.app/Contents/Developer
# Local Xcode installations usually have the unversioned app name.
if [[ ! -d "$DEVELOPER_DIR" ]]; then
  export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi
expected_xcode=$'Xcode 27.2\nBuild version 27B52'
actual_xcode=$(xcodebuild -version)
sdk_version=$(xcrun --sdk macosx --show-sdk-version)
printf '%s\nmacOS SDK %s\n' "$actual_xcode" "$sdk_version"
if [[ "$actual_xcode" != "$expected_xcode" || "$sdk_version" != 27.2 ]]; then
  echo "Expected Xcode 27.2 (27B52) and macOS SDK 27.2" >&2
  exit 1
fi

sdk_root=$(xcrun --sdk macosx --show-sdk-path)
{
  echo "DEVELOPER_DIR=$DEVELOPER_DIR"
  echo "SDKROOT=$sdk_root"
} >> "$GITHUB_ENV"
