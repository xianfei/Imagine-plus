#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
MACOS_DIR="$ROOT_DIR/macos"

PROFILE="${1:-debug}"                       # Swift build profile: debug or release
BUILD_MODE="${BUILD_MODE:-all}"             # all | compile | bundle
# Always compile the Rust codec engine in release mode so image optimization
# runs at full native speed (opt-level=3 + LTO + SIMD), even during UI debug builds.
RUST_PROFILE="${RUST_PROFILE:-release}"
RUST_TARGET="${RUST_TARGET:-}"              # e.g. aarch64-apple-darwin or x86_64-apple-darwin
APP_BUNDLE_NAME="${APP_BUNDLE_NAME:-Imagine+.app}"
SIGN_IDENTITY="${SIGN_IDENTITY:-}"          # empty = ad-hoc sign (-)
OUTPUT_DMG="${OUTPUT_DMG:-}"                # optional path to write a compressed .dmg

if [[ -z "${APP_VERSION:-}" ]]; then
  if command -v jq >/dev/null 2>&1; then
    APP_VERSION="$(jq -er .version "$ROOT_DIR/src-tauri/tauri.conf.json")"
  else
    APP_VERSION="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$ROOT_DIR/src-tauri/tauri.conf.json")"
  fi
fi

CARGO_ARGS=(--manifest-path "$ROOT_DIR/src-tauri/Cargo.toml" -p imagine-ffi)
if [[ "$RUST_PROFILE" == "release" ]]; then
  CARGO_ARGS+=(--release)
fi

SWIFT_TRIPLE=""
if [[ -n "$RUST_TARGET" ]]; then
  CARGO_ARGS+=(--target "$RUST_TARGET")
  case "$RUST_TARGET" in
    aarch64-apple-darwin) SWIFT_TRIPLE="arm64-apple-macosx" ;;
    x86_64-apple-darwin)  SWIFT_TRIPLE="x86_64-apple-macosx" ;;
    *) echo "Unsupported RUST_TARGET: $RUST_TARGET" >&2; exit 1 ;;
  esac
  RUST_LIB="$ROOT_DIR/src-tauri/target/$RUST_TARGET/$RUST_PROFILE/libimagine_ffi.a"
else
  RUST_LIB="$ROOT_DIR/src-tauri/target/$RUST_PROFILE/libimagine_ffi.a"
fi

if [[ "$PROFILE" == "release" ]]; then
  SWIFT_CONFIG="release"
else
  SWIFT_CONFIG="debug"
fi

SDK_VER="$(xcrun --sdk macosx --show-sdk-version)"
SWIFT_ARGS=(-c "$SWIFT_CONFIG")
if [[ -n "$SWIFT_TRIPLE" ]]; then
  SWIFT_ARGS+=(--triple "$SWIFT_TRIPLE")
fi

if [[ "$BUILD_MODE" == "all" || "$BUILD_MODE" == "compile" ]]; then
  echo "==> [1/3] Building Rust FFI library ($RUST_PROFILE${RUST_TARGET:+ / $RUST_TARGET})..."
  cargo build "${CARGO_ARGS[@]}"

  mkdir -p "$MACOS_DIR/Libs"
  ln -sf "$RUST_LIB" "$MACOS_DIR/Libs/libimagine_ffi.a"

  echo "==> [2/3] Building SwiftUI macOS app ($SWIFT_CONFIG${SWIFT_TRIPLE:+ / $SWIFT_TRIPLE}, SDK $SDK_VER)..."
  (
    cd "$MACOS_DIR"
    swift build "${SWIFT_ARGS[@]}" \
      -Xlinker -platform_version -Xlinker macos -Xlinker 26.0 -Xlinker "$SDK_VER"
  )
fi

BIN_PATH="$(cd "$MACOS_DIR" && swift build "${SWIFT_ARGS[@]}" --show-bin-path)/ImagineMac"

# Both desktop clients use the same pre-rendered HDR examples.
HDR_EXAMPLES=("$ROOT_DIR"/modules/renderer/images/hdr-{natural,vivid}.jpg)
if [[ "$BUILD_MODE" == "compile" ]]; then
  cp "${HDR_EXAMPLES[@]}" "$(dirname "$BIN_PATH")/"
  echo "==> Compiled binary: $BIN_PATH"
  exit 0
fi

APP_BUNDLE="$MACOS_DIR/.build/$APP_BUNDLE_NAME"

echo "==> [3/3] Assembling $APP_BUNDLE (v$APP_VERSION)..."
rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$BIN_PATH" "$APP_BUNDLE/Contents/MacOS/ImagineMac"
cp "${HDR_EXAMPLES[@]}" "$APP_BUNDLE/Contents/Resources/"
cp "$ROOT_DIR/src-tauri/icons/icon.icns" "$APP_BUNDLE/Contents/Resources/AppIcon.icns"

cat > "$APP_BUNDLE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleLocalizations</key>
    <array>
        <string>en</string><string>zh-Hans</string><string>es</string><string>fr</string>
        <string>de</string><string>it</string><string>nl</string><string>pl</string>
        <string>ru</string><string>sv</string><string>hr</string><string>sr</string>
        <string>ar</string><string>fa</string>
    </array>
    <key>CFBundleDisplayName</key>
    <string>Imagine+</string>
    <key>CFBundleExecutable</key>
    <string>ImagineMac</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.meowtec.imagine.plus</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>ImaginePlus</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${APP_VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${APP_VERSION}</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.graphics-design</string>
    <key>LSMinimumSystemVersion</key>
    <string>26.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Image</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.png</string>
                <string>public.jpeg</string>
                <string>org.webmproject.webp</string>
                <string>com.compuserve.gif</string>
                <string>public.avif</string>
                <string>public.heic</string>
                <string>public.heif</string>
                <string>com.microsoft.bmp</string>
                <string>com.adobe.pdf</string>
                <string>public.camera-raw-image</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
PLIST

if [[ -n "$SIGN_IDENTITY" ]]; then
  codesign --force --deep --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP_BUNDLE"
else
  codesign --force --deep --sign - "$APP_BUNDLE" >/dev/null 2>&1 || true
fi

if [[ -n "$OUTPUT_DMG" ]]; then
  echo "==> Packaging DMG -> $OUTPUT_DMG..."
  mkdir -p "$(dirname "$OUTPUT_DMG")"
  rm -f "$OUTPUT_DMG"
  STAGE_DIR="$(mktemp -d)"
  trap 'rm -rf "$STAGE_DIR"' EXIT
  cp -R "$APP_BUNDLE" "$STAGE_DIR/"
  ln -s /Applications "$STAGE_DIR/Applications"
  hdiutil create \
    -volname "ImaginePlus" \
    -srcfolder "$STAGE_DIR" \
    -ov \
    -format UDZO \
    "$OUTPUT_DMG"
  if [[ -n "$SIGN_IDENTITY" ]]; then
    codesign --force --timestamp --sign "$SIGN_IDENTITY" "$OUTPUT_DMG"
  fi
fi

echo "==> Done! Launch with:"
echo "    open \"$APP_BUNDLE\""
