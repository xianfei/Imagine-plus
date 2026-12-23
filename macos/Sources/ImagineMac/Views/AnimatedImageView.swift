import AppKit
import ImageIO
import SwiftUI

/// Decoded frame sequence from ImageIO (`CGImageSource`), supporting still images
/// (including native HEIC/AVIF/WebP/PNG/JPEG/BMP with EXIF orientation applied)
/// AND animated GIF/APNG/WebP/AVIF.
struct DecodedImageSequence: @unchecked Sendable {
    let frames: [CGImage]
    let durations: [TimeInterval]
    let pixelSize: CGSize

    var isAnimated: Bool {
        frames.count > 1
    }

    static func load(url: URL, maxPixelDimension: Int? = nil, hdrEnabled: Bool = false) -> DecodedImageSequence? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else {
            return nil
        }
        let count = CGImageSourceGetCount(source)
        guard count > 0 else { return nil }

        // Determine true EXIF-oriented pixel size from first frame properties
        var pixelSize = CGSize.zero
        if let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] {
            let w = (props[kCGImagePropertyPixelWidth] as? NSNumber)?.doubleValue ?? 0
            let h = (props[kCGImagePropertyPixelHeight] as? NSNumber)?.doubleValue ?? 0
            let orientation = (props[kCGImagePropertyOrientation] as? NSNumber)?.uint32Value ?? 1
            if orientation >= 5 && orientation <= 8 {
                pixelSize = CGSize(width: h, height: w)
            } else {
                pixelSize = CGSize(width: w, height: h)
            }
        }

        let decodeRequest: CFString = hdrEnabled ? kCGImageSourceDecodeToHDR : kCGImageSourceDecodeToSDR

        // Fast path for single-frame images: always apply EXIF transform via thumbnail API
        // (and downsample smoothly if maxPixelDimension is specified)
        if count == 1 {
            let targetMax: Int = {
                if let maxDim = maxPixelDimension {
                    return maxDim
                }
                let naturalMax = Int(max(pixelSize.width, pixelSize.height))
                return naturalMax > 0 ? naturalMax : 4096
            }()

            var opts: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: targetMax,
                kCGImageSourceShouldCacheImmediately: true,
                kCGImageSourceDecodeRequest: decodeRequest,
            ]
            var fallbackOpts: [CFString: Any] = [
                kCGImageSourceShouldCacheImmediately: true,
                kCGImageSourceDecodeRequest: decodeRequest,
            ]
            if hdrEnabled {
                opts[kCGImageSourceShouldAllowFloat] = true
                fallbackOpts[kCGImageSourceShouldAllowFloat] = true
            }
            let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, opts as CFDictionary)
                ?? CGImageSourceCreateImageAtIndex(source, 0, fallbackOpts as CFDictionary)
            guard let cgImage else { return nil }
            let size = pixelSize.width > 0 ? pixelSize : CGSize(width: cgImage.width, height: cgImage.height)
            return DecodedImageSequence(frames: [cgImage], durations: [0], pixelSize: size)
        }

        // Animated sequence: decode frames + per-frame delays
        let frameLimit = min(count, 240)
        // Keep live animation buffers bounded too. Never upscale a small frame.
        let budget = (maxPixelDimension ?? 4096) <= 640 ? 24 : 192
        let framePixels = budget * 1024 * 1024 / (hdrEnabled ? 8 : 4) / frameLimit
        let aspect = max(pixelSize.width, pixelSize.height, 1) / max(min(pixelSize.width, pixelSize.height), 1)
        let frameDimension = max(1, min(maxPixelDimension ?? 4096, Int(sqrt(CGFloat(framePixels) * aspect))))
        var frames: [CGImage] = []
        var durations: [TimeInterval] = []
        frames.reserveCapacity(frameLimit)
        durations.reserveCapacity(frameLimit)

        for index in 0..<frameLimit {
            var opts: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: frameDimension,
                kCGImageSourceDecodeRequest: decodeRequest,
            ]
            if hdrEnabled { opts[kCGImageSourceShouldAllowFloat] = true }
            let cgImage = CGImageSourceCreateThumbnailAtIndex(source, index, opts as CFDictionary)
            guard let cgImage else { continue }
            frames.append(cgImage)
            durations.append(frameDuration(source: source, index: index))
        }

        guard !frames.isEmpty else { return nil }
        if pixelSize == .zero, let first = frames.first {
            pixelSize = CGSize(width: first.width, height: first.height)
        }
        return DecodedImageSequence(frames: frames, durations: durations, pixelSize: pixelSize)
    }

    private static func frameDuration(source: CGImageSource, index: Int) -> TimeInterval {
        guard let props = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any] else {
            return 0.1
        }
        let dicts: [CFString] = [
            kCGImagePropertyGIFDictionary,
            kCGImagePropertyPNGDictionary,
            kCGImagePropertyWebPDictionary,
            kCGImagePropertyHEICSDictionary,
        ]
        for key in dicts {
            if let dict = props[key] as? [CFString: Any] {
                if let unclamped = dict["UnclampedDelayTime" as CFString] as? Double, unclamped > 0.01 {
                    return unclamped
                }
                if let delay = dict["DelayTime" as CFString] as? Double, delay > 0.01 {
                    return delay
                }
            }
        }
        return 0.1
    }
}

/// Separate bounded thumbnail queue and high-priority viewer queue so decoding
/// hundreds of grid thumbnails never starves Swift's cooperative pool or the
/// interactive comparison viewer.
private enum ImageDecodeExecutor {
    private static let thumbnailQueue: OperationQueue = {
        let q = OperationQueue()
        q.name = "com.imagine.plus.thumbnail-decode"
        q.qualityOfService = .utility
        q.maxConcurrentOperationCount = 3
        return q
    }()

    private static let viewerQueue = DispatchQueue(
        label: "com.imagine.plus.viewer-decode",
        qos: .userInteractive,
        attributes: .concurrent
    )

    private struct Key: Hashable {
        let url: URL
        let dimension: Int?
        let hdr: Bool
        let viewer: Bool
    }

    @MainActor private static var pending: [Key: Task<DecodedImageSequence?, Never>] = [:]

    @MainActor static func decode(
        url: URL, maxPixelDimension: Int?, hdrEnabled: Bool, highPriority: Bool
    ) async -> DecodedImageSequence? {
        let key = Key(url: url, dimension: maxPixelDimension, hdr: hdrEnabled, viewer: highPriority)
        if let existing = pending[key] { return await existing.value }
        let work = Task {
            await performDecode(url: url, maxPixelDimension: maxPixelDimension,
                                hdrEnabled: hdrEnabled, highPriority: highPriority)
        }
        pending[key] = work
        defer { pending[key] = nil }
        return await work.value
    }

    private static func performDecode(
        url: URL,
        maxPixelDimension: Int?,
        hdrEnabled: Bool,
        highPriority: Bool
    ) async -> DecodedImageSequence? {
        await withCheckedContinuation { continuation in
            if highPriority {
                viewerQueue.async {
                    continuation.resume(
                        returning: DecodedImageSequence.load(
                            url: url,
                            maxPixelDimension: maxPixelDimension,
                            hdrEnabled: hdrEnabled
                        )
                    )
                }
            } else {
                thumbnailQueue.addOperation {
                    continuation.resume(
                        returning: DecodedImageSequence.load(
                            url: url,
                            maxPixelDimension: maxPixelDimension,
                            hdrEnabled: hdrEnabled
                        )
                    )
                }
            }
        }
    }
}

/// Thread-safe in-memory thumbnail & image sequence cache so scrolling
/// `LazyVGrid` never re-decodes images from disk on cell reuse.
final class ImageSequenceCache: @unchecked Sendable {
    static let shared = ImageSequenceCache()

    private let cache: NSCache<NSString, Box> = {
        let c = NSCache<NSString, Box>()
        c.countLimit = 250
        c.totalCostLimit = 256 * 1024 * 1024
        return c
    }()

    private let viewerCache: NSCache<NSString, Box> = {
        let c = NSCache<NSString, Box>()
        c.countLimit = 6
        c.totalCostLimit = 256 * 1024 * 1024
        return c
    }()

    private let pressure = DispatchSource.makeMemoryPressureSource(eventMask: [.warning, .critical], queue: .global())

    private init() {
        pressure.setEventHandler { [weak self] in
            self?.cache.removeAllObjects()
            self?.viewerCache.removeAllObjects()
            RustBridge.clearMemoryCache()
        }
        pressure.resume()
    }

    final class Box {
        let sequence: DecodedImageSequence
        init(_ sequence: DecodedImageSequence) {
            self.sequence = sequence
        }
    }

    private func key(url: URL, maxPixelDimension: Int?, hdrEnabled: Bool) -> NSString {
        "\(url.path)#\(maxPixelDimension ?? 0)#\(hdrEnabled ? "hdr" : "sdr")" as NSString
    }

    func get(
        url: URL,
        maxPixelDimension: Int?,
        hdrEnabled: Bool,
        highPriority: Bool = false
    ) -> DecodedImageSequence? {
        let target = highPriority ? viewerCache : cache
        return target.object(forKey: key(url: url, maxPixelDimension: maxPixelDimension, hdrEnabled: hdrEnabled))?.sequence
    }

    func set(
        _ sequence: DecodedImageSequence,
        url: URL,
        maxPixelDimension: Int?,
        hdrEnabled: Bool,
        highPriority: Bool = false
    ) {
        let target = highPriority ? viewerCache : cache
        let approxBytes = sequence.frames.reduce(0) { acc, img in
            acc + img.bytesPerRow * img.height
        }
        guard approxBytes <= target.totalCostLimit,
              !sequence.isAnimated || approxBytes <= target.totalCostLimit / 4 else { return }
        target.setObject(
            Box(sequence),
            forKey: key(url: url, maxPixelDimension: maxPixelDimension, hdrEnabled: hdrEnabled),
            cost: max(approxBytes, 1024)
        )
    }
}

/// Native SwiftUI image renderer that loads via ImageIO on dedicated queues,
/// caches decoded thumbnails in memory, and supports animated GIF/APNG/WebP/AVIF.
struct NativeImageView: View {
    let url: URL
    var paused: Bool = false
    var maxPixelDimension: Int? = nil
    var hdrEnabled: Bool = false
    var dynamicRange: Image.DynamicRange = .high
    var highPriority: Bool = false
    var contentMode: ContentMode = .fit
    var onLoadedSize: ((CGSize) -> Void)? = nil

    @State private var sequence: DecodedImageSequence?
    @State private var loadedKey: LoadKey?
    @State private var loadFailed: Bool = false
    @State private var frameIndex: Int = 0

    private var currentKey: LoadKey {
        LoadKey(dimension: maxPixelDimension, url: url, hdrEnabled: hdrEnabled)
    }

    private var resolvedSequence: DecodedImageSequence? {
        if loadedKey == currentKey, let sequence {
            return sequence
        }
        if let cached = ImageSequenceCache.shared.get(
            url: url,
            maxPixelDimension: maxPixelDimension,
            hdrEnabled: hdrEnabled,
            highPriority: highPriority
        ) {
            return cached
        }
        // Keep previous frame visible while re-encoding or toggling HDR (avoids flicker)
        return sequence
    }

    var body: some View {
        Group {
            if let seq = resolvedSequence, !seq.frames.isEmpty {
                let safeIndex = paused ? 0 : (frameIndex % seq.frames.count)
                Image(decorative: seq.frames[safeIndex], scale: 1.0)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: contentMode)
                    .allowedDynamicRange(hdrEnabled ? dynamicRange : .standard)
            } else if loadFailed {
                Image(systemName: "photo.badge.exclamationmark")
                    .font(.system(size: 24))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ProgressView()
                    .controlSize(.small)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: currentKey) {
            frameIndex = 0
            loadFailed = false

            let key = currentKey
            if let cached = ImageSequenceCache.shared.get(
                url: key.url,
                maxPixelDimension: maxPixelDimension,
                hdrEnabled: key.hdrEnabled,
                highPriority: highPriority
            ) {
                sequence = cached
                loadedKey = key
                onLoadedSize?(cached.pixelSize)
                return
            }

            let maxDim = maxPixelDimension
            let loaded = await ImageDecodeExecutor.decode(
                url: key.url,
                maxPixelDimension: maxDim,
                hdrEnabled: key.hdrEnabled,
                highPriority: highPriority
            )
            guard !Task.isCancelled else { return }

            if let loaded {
                ImageSequenceCache.shared.set(
                    loaded,
                    url: key.url,
                    maxPixelDimension: maxDim,
                    hdrEnabled: key.hdrEnabled,
                    highPriority: highPriority
                )
                sequence = loaded
                loadedKey = key
                onLoadedSize?(loaded.pixelSize)
            } else {
                loadFailed = true
            }
        }
        .task(id: PlaybackKey(url: url, paused: paused, frameCount: resolvedSequence?.frames.count ?? 0)) {
            guard !paused, let seq = resolvedSequence, seq.isAnimated else { return }
            while !Task.isCancelled {
                let current = frameIndex % seq.frames.count
                let delay = max(seq.durations[current], 0.02)
                try? await Task.sleep(for: .seconds(delay))
                guard !Task.isCancelled else { break }
                frameIndex = (current + 1) % seq.frames.count
            }
        }
    }

    private struct LoadKey: Equatable {
        let dimension: Int?
        let url: URL
        let hdrEnabled: Bool
    }

    private struct PlaybackKey: Equatable {
        let url: URL
        let paused: Bool
        let frameCount: Int
    }
}
