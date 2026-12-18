#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
MACOS_DIR="$ROOT_DIR/macos"
PROFILE="${1:-debug}" # Swift build profile: debug or release
# Always compile the Rust codec engine in release mode so image optimization
# runs at full native speed (opt-level=3 + LTO + SIMD), even during UI debug builds.
RUST_PROFILE="${RUST_PROFILE:-release}"

if [[ "$RUST_PROFILE" == "release" ]]; then
  CARGO_FLAG="--release"
else
  CARGO_FLAG=""
fi

if [[ "$PROFILE" == "release" ]]; then
  SWIFT_CONFIG="release"
else
  SWIFT_CONFIG="debug"
fi

echo "==> [1/3] Building Rust FFI library ($RUST_PROFILE)..."
cargo build --manifest-path "$ROOT_DIR/src-tauri/Cargo.toml" -p imagine-ffi $CARGO_FLAG

mkdir -p "$MACOS_DIR/Libs"
ln -sf "$ROOT_DIR/src-tauri/target/$RUST_PROFILE/libimagine_ffi.a" "$MACOS_DIR/Libs/libimagine_ffi.a"

echo "==> [2/3] Building SwiftUI macOS app ($SWIFT_CONFIG)..."
cd "$MACOS_DIR"
swift build -c "$SWIFT_CONFIG"

BIN_PATH="$(swift build -c "$SWIFT_CONFIG" --show-bin-path)/ImagineMac"
APP_BUNDLE="$MACOS_DIR/.build/Imagine+.app"

echo "==> [3/3] Assembling $APP_BUNDLE..."
rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$BIN_PATH" "$APP_BUNDLE/Contents/MacOS/ImagineMac"
cp "$ROOT_DIR/src-tauri/icons/icon.icns" "$APP_BUNDLE/Contents/Resources/AppIcon.icns"

cat > "$APP_BUNDLE/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Imagine+</string>
    <key>CFBundleExecutable</key>
    <string>ImagineMac</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.imagine.plus.macos</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Imagine+</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.12.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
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
            <string>Viewer</string>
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
            </array>
        </dict>
    </array>
</dict>
</plist>
PLIST

codesign --force --deep --sign - "$APP_BUNDLE" >/dev/null 2>&1 || true

echo "==> Done! Launch with:"
echo "    open \"$APP_BUNDLE\""
