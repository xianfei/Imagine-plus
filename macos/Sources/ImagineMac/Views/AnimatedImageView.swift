import AppKit
import ImageIO
import SwiftUI

/// Decoded frame sequence from ImageIO (`CGImageSource`), supporting still images
/// (including native HEIC/AVIF/WebP/PNG/JPEG/BMP with EXIF orientation applied)
/// AND animated GIF/APNG/WebP/AVIF.
struct DecodedImageSequence: @unchecked Sendable {
    let frames: [NSImage]
    let durations: [TimeInterval]
    let pixelSize: CGSize

    var isAnimated: Bool {
        frames.count > 1
    }

    static func load(url: URL, maxPixelDimension: Int? = nil) -> DecodedImageSequence? {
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

        // Fast path for single-frame images: always apply EXIF transform via thumbnail API
        // (and downsample smoothly if maxPixelDimension is specified)
        if count == 1 {
            let targetMax: Int = {
                if let maxDim = maxPixelDimension {
                    return maxDim
                }
                let naturalMax = Int(max(pixelSize.width, pixelSize.height))
                return naturalMax > 0 ? min(naturalMax, 4096) : 4096
            }()

            let opts: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: targetMax,
                kCGImageSourceShouldCacheImmediately: true,
            ]
            let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, opts as CFDictionary)
                ?? CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary)
            guard let cgImage else { return nil }
            let size = pixelSize.width > 0 ? pixelSize : CGSize(width: cgImage.width, height: cgImage.height)
            let nsImage = NSImage(cgImage: cgImage, size: NSSize(width: cgImage.width, height: cgImage.height))
            return DecodedImageSequence(frames: [nsImage], durations: [0], pixelSize: size)
        }

        // Animated sequence: decode frames + per-frame delays
        let frameLimit = min(count, 240)
        var frames: [NSImage] = []
        var durations: [TimeInterval] = []
        frames.reserveCapacity(frameLimit)
        durations.reserveCapacity(frameLimit)

        for index in 0..<frameLimit {
            let cgImage: CGImage?
            if let maxDim = maxPixelDimension {
                let opts: [CFString: Any] = [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true,
                    kCGImageSourceThumbnailMaxPixelSize: maxDim,
                ]
                cgImage = CGImageSourceCreateThumbnailAtIndex(source, index, opts as CFDictionary)
            } else {
                cgImage = CGImageSourceCreateImageAtIndex(source, index, nil)
            }
            guard let cgImage else { continue }
            frames.append(NSImage(cgImage: cgImage, size: NSSize(width: cgImage.width, height: cgImage.height)))
            durations.append(frameDuration(source: source, index: index))
        }

        guard !frames.isEmpty else { return nil }
        if pixelSize == .zero, let first = frames.first {
            pixelSize = first.size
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

    static func decode(url: URL, maxPixelDimension: Int?, highPriority: Bool) async -> DecodedImageSequence? {
        await withCheckedContinuation { continuation in
            if highPriority {
                viewerQueue.async {
                    continuation.resume(returning: DecodedImageSequence.load(url: url, maxPixelDimension: maxPixelDimension))
                }
            } else {
                thumbnailQueue.addOperation {
                    continuation.resume(returning: DecodedImageSequence.load(url: url, maxPixelDimension: maxPixelDimension))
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

    final class Box {
        let sequence: DecodedImageSequence
        init(_ sequence: DecodedImageSequence) {
            self.sequence = sequence
        }
    }

    private func key(url: URL, maxPixelDimension: Int?) -> NSString {
        "\(url.path)#\(maxPixelDimension ?? 0)" as NSString
    }

    func get(url: URL, maxPixelDimension: Int?) -> DecodedImageSequence? {
        cache.object(forKey: key(url: url, maxPixelDimension: maxPixelDimension))?.sequence
    }

    func set(_ sequence: DecodedImageSequence, url: URL, maxPixelDimension: Int?) {
        let approxBytes = sequence.frames.reduce(0) { acc, img in
            acc + Int(img.size.width * img.size.height * 4)
        }
        cache.setObject(
            Box(sequence),
            forKey: key(url: url, maxPixelDimension: maxPixelDimension),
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
    var highPriority: Bool = false
    var contentMode: ContentMode = .fit
    var onLoadedSize: ((CGSize) -> Void)? = nil

    @State private var sequence: DecodedImageSequence?
    @State private var loadedURL: URL?
    @State private var loadFailed: Bool = false
    @State private var frameIndex: Int = 0

    private var resolvedSequence: DecodedImageSequence? {
        if loadedURL == url, let sequence {
            return sequence
        }
        if let cached = ImageSequenceCache.shared.get(url: url, maxPixelDimension: maxPixelDimension) {
            return cached
        }
        // Keep previous frame visible while re-encoding same viewer slot (avoids flicker)
        return sequence
    }

    var body: some View {
        Group {
            if let seq = resolvedSequence, !seq.frames.isEmpty {
                let safeIndex = paused ? 0 : (frameIndex % seq.frames.count)
                Image(nsImage: seq.frames[safeIndex])
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: contentMode)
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
        .task(id: url) {
            frameIndex = 0
            loadFailed = false

            if let cached = ImageSequenceCache.shared.get(url: url, maxPixelDimension: maxPixelDimension) {
                sequence = cached
                loadedURL = url
                onLoadedSize?(cached.pixelSize)
                return
            }

            let targetURL = url
            let maxDim = maxPixelDimension
            let loaded = await ImageDecodeExecutor.decode(
                url: targetURL,
                maxPixelDimension: maxDim,
                highPriority: highPriority
            )
            guard !Task.isCancelled else { return }

            if let loaded {
                if !highPriority {
                    ImageSequenceCache.shared.set(loaded, url: targetURL, maxPixelDimension: maxDim)
                }
                sequence = loaded
                loadedURL = targetURL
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

    private struct PlaybackKey: Equatable {
        let url: URL
        let paused: Bool
        let frameCount: Int
    }
}
