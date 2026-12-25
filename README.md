# Imagine Plus

A fast, lightweight desktop app for batch image optimization, resizing, and format conversion on **macOS**, **Windows**, and **Linux** — powered by a shared native Rust codec engine (`imagine-core`).

## Two Desktop Editions

### Native macOS SwiftUI Edition (macOS 26+)

Built natively with **SwiftUI** and Apple's **Liquid Glass** design language on top of `imagine-core` via FFI (`imagine-ffi`). Requires **macOS 26 or later**.

![Imagine+ Native macOS SwiftUI Edition](docs/macos-swiftui-preview.webp)

### Cross-Platform Tauri 2 Edition (macOS, Windows, Linux)

Built with [Tauri 2](https://v2.tauri.app/) + React using the system webview (no Electron or Node.js runtime). Supports live switching between **Classic**, **Modern Light**, and **Modern Dark** appearances (similar to SwiftUI Edition).

![Classic Tauri Screenshot](https://github.com/user-attachments/assets/a0ad2640-41bc-48e1-8f7e-95c95886c2b7)

## Highlights

- **Wide format & animation support**: JPG, PNG / APNG, WebP, AVIF, HEIC, GIF, BMP, multi-page PDF, and camera RAW (macOS)
- **Interactive split comparison**: inspect before/after side by side with zoom (`Fit` / `1:1` / up to `16×`), pan, backdrop swatches, live quality/format tuning, and HDR preview toggle
- **HDR, 10-bit & RAW workflow**: preserve 10-bit output for high bit-depth AVIF/HEIC sources, enable in-app HDR preview, or choose between **Natural** and **Vivid** highlight tone mapping when exporting to SDR
- **PDF page rendering**: import single- or multi-page PDFs with configurable DPI (72 / 150 / 300 / custom 36–600 PPI) and optional white background fill
- **Batch resizing**: constrain by max long edge, max short edge, or percentage scale across the whole queue
- **Flexible defaults & Quality Matrix**: map default output formats per input format, override quality/colors per input → output pair, keep EXIF/ICC metadata, toggle progressive JPEG, and view total original vs. output sizes
- **14 languages** across both Tauri and SwiftUI

<img width="500" alt="Batch resize panel" src="https://github.com/user-attachments/assets/8ec2e38c-8ba5-4415-ba21-bb1855e87f34" />

## Supported Format Conversions

| Output \ Input | JPG | PNG / APNG | WebP | AVIF | HEIC | GIF | BMP | PDF | RAW *(macOS)* |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **JPG** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **PNG / APNG** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **WebP** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **AVIF** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **HEIC** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **GIF** | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |

- **Animations**: GIF, APNG (`.png` / `.apng`), animated WebP, and animated AVIF (`.avif` / `.avifs`) can be compressed, resized, and converted freely between all four animated formats. Use the animation badge to pause/play previews, or export the first frame only. Converting an animation to a static format (JPG, HEIC, or still mode) prompts before discarding frames.
- **PDF**: Each page is rasterized via `hayro` at the configured PPI and added as an image task.
- **Camera RAW (macOS only)**: Decoded via macOS ImageIO / CoreImage with HDR / high-bit-depth support.

## Install

Download prebuilt binaries for **macOS**, **Windows**, and **Linux** (`x64` and `arm64`) from [GitHub Releases](https://github.com/xianfei/Imagine-plus/releases).

### macOS *(Signed & Notarized)*

| Edition | Apple Silicon (`arm64`) | Intel (`x64`) | Requirement |
| --- | --- | --- | --- |
| **Native SwiftUI** | `ImaginePlus_macOS_<version>_arm64-swiftui.dmg` | `ImaginePlus_macOS_<version>_x64-swiftui.dmg` | macOS 26+ |
| **Tauri 2** | `ImaginePlus_macOS_<version>_arm64-tauri.dmg` | `ImaginePlus_macOS_<version>_x64-tauri.dmg` | Earlier macOS or Classic/Modern web UI |

Open the `.dmg` and drag **ImaginePlus.app** to **Applications**.

### Windows (`x64` & `arm64`)

- **NSIS Installer**: `ImaginePlus_Windows_<version>_<arch>-setup.exe`
- **MSI Installer**: `ImaginePlus_Windows_<version>_<arch>_en-US.msi`
- **Portable (no install)**: `ImaginePlus_Windows_<version>_<arch>-portable.exe`

### Linux (`x64` & `arm64`)

- **Debian / Ubuntu (`.deb`)**:
  ```bash
  sudo apt install ./ImaginePlus_Linux_<version>_<arch>.deb
  ```
- **Fedora / RHEL / openSUSE (`.rpm`)**:
  ```bash
  sudo dnf install ./ImaginePlus_Linux_<version>_<arch>.rpm
  ```
- **AppImage**:
  ```bash
  chmod +x ImaginePlus_Linux_<version>_<arch>.AppImage
  ./ImaginePlus_Linux_<version>_<arch>.AppImage
  ```

## Build and Contribute

### Architecture

```mermaid
flowchart TB
    subgraph TauriApp["Cross-Platform Edition (macOS / Windows / Linux)"]
        ReactUI["React + Redux UI (modules/renderer/)"]
        Bridge["ImagineAPI Bridge (modules/bridge/)"]
        TauriShell["Tauri 2 Rust Shell (src-tauri/src/)"]
        ReactUI -->|"IPC invoke & events"| Bridge
        Bridge --> TauriShell
    end

    subgraph SwiftApp["Native macOS Edition (macOS 26+)"]
        SwiftUI["SwiftUI Liquid Glass UI (macos/Sources/ImagineMac/)"]
        FFI["C ABI FFI Static Lib (src-tauri/crates/imagine-ffi/)"]
        SwiftUI -->|"CImagineFFI / RustBridge"| FFI
    end

    subgraph Core["Shared Native Rust Engine (src-tauri/crates/imagine-core/)"]
        Pipeline["Optimization Pipeline, Resource Budgets & Cache"]
        Codecs["Codecs: mozjpeg, imagequant/png, webpx, ravif, libavif/libaom, heifer, gif"]
        Extras["PDF (hayro), SIMD Resize (fast_image_resize), Color/HDR (moxcms), EXIF/ICC (img-parts)"]
        MacDecode["macOS ImageIO / CoreImage (RAW & HDR decode)"]
        Pipeline --> Codecs
        Pipeline --> Extras
        Pipeline --> MacDecode
    end

    TauriShell --> Pipeline
    FFI --> Pipeline
```

- **`src-tauri/crates/imagine-core`**: Shared native Rust image processing engine (decode, encode, color management, HDR tone mapping, PDF rendering, SIMD resizing, and content-addressed caching).
- **`src-tauri/` + `modules/`**: Cross-platform Tauri 2 desktop app — React/Redux/Vite renderer talks through `modules/bridge/` to the Rust Tauri shell (`src-tauri/src/`), which calls `imagine-core` directly. Node.js is only used at build time; the shipped app contains no Node.js runtime.
- **`src-tauri/crates/imagine-ffi` + `macos/`**: Native macOS SwiftUI app calling `imagine-core` through the statically linked C FFI library (`libimagine_ffi.a`).

### Prerequisites

- **All platforms**: [Node.js](https://nodejs.org/) 20+, [Rust](https://rustup.rs/) (stable), and **CMake 3.22+** (required to build `libaom-sys` for AVIF).
- **x86_64 builds** (`Windows x64`, `Linux x64`, `macOS x64`): **NASM** (required for `rav1e`'s x86_64 SIMD assembly; `arm64` uses NEON and does not require NASM).
- **Linux**:
  ```bash
  sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev \
    librsvg2-dev patchelf libgtk-3-dev xdg-utils
  ```
- **macOS SwiftUI edition**: Xcode with **macOS 26+ SDK** (Swift 6.2+).

### Build & Test Commands

```bash
git clone https://github.com/xianfei/Imagine-plus.git
cd Imagine-plus
npm install

# Tauri 2 app
npm run dev       # run Vite dev server + Tauri backend
npm run build     # build renderer + release bundle in src-tauri/target/release/bundle

# Native macOS SwiftUI app (requires macOS 26+ SDK / Xcode)
./macos/build-app.sh release
# Optional: package a DMG directly
OUTPUT_DMG=dist/ImaginePlus.dmg ./macos/build-app.sh release

# Checks & tests
npm run lint                                    # tsc --noEmit + ESLint
npm test                                        # tsc --noEmit + Jest
cargo test --manifest-path src-tauri/Cargo.toml # Rust core & FFI tests
swift test --package-path macos                 # macOS SwiftUI localization tests
```

### Licensing & Known Notes

- PNG palette quantization uses [libimagequant](https://github.com/ImageOptim/libimagequant) (`pngquant`), which is licensed under **GPL-3.0-or-later**. Distributed binaries bundling `libimagequant` are therefore subject to **GPL-3.0**.
- Interlaced (Adam7) PNG output is not supported because the Rust `png` encoder does not write Adam7 interlaced streams.

## Built On

- **Desktop Shells**: [Tauri 2](https://v2.tauri.app/) (cross-platform), [SwiftUI](https://developer.apple.com/xcode/swiftui/) (native macOS 26+)
- **Image Codecs & Processing**: [mozjpeg](https://github.com/mozilla/mozjpeg) (JPEG), [libimagequant](https://github.com/ImageOptim/libimagequant) & [png](https://github.com/image-rs/image-png) (PNG/APNG), [webpx](https://crates.io/crates/webpx) / [libwebp](https://developers.google.com/speed/webp) (WebP), [ravif](https://github.com/kornelski/cavif-rs) & [libavif](https://github.com/AOMediaCodec/libavif) / [libaom](https://aomedia.googlesource.com/aom/) (AVIF), [heifer](https://crates.io/crates/heifer) (HEIC), [hayro](https://github.com/LaurenzV/hayro) (PDF), [fast_image_resize](https://github.com/cykooz/fast_image_resize) (SIMD Lanczos3), [moxcms](https://github.com/awxkee/moxcms) & [img-parts](https://github.com/image-rs/img-parts) (ICC/EXIF), [image-rs](https://github.com/image-rs/image)
