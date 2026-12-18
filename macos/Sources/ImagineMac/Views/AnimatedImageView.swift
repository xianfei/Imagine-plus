import AppKit
import ImageIO
import SwiftUI

/// Decoded frame sequence from ImageIO (`CGImageSource`), supporting still images
/// (including native HEIC/AVIF/WebP/PNG/JPEG/BMP) AND animated GIF/APNG/WebP/AVIF.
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

        // Determine pixel size from first frame properties
        var pixelSize = CGSize.zero
        if let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] {
            let w = (props[kCGImagePropertyPixelWidth] as? CGFloat) ?? 0
            let h = (props[kCGImagePropertyPixelHeight] as? CGFloat) ?? 0
            let orientation = (props[kCGImagePropertyOrientation] as? UInt32) ?? 1
            if orientation >= 5 && orientation <= 8 {
                pixelSize = CGSize(width: h, height: w)
            } else {
                pixelSize = CGSize(width: w, height: h)
            }
        }

        // Fast path for single-frame images with optional thumbnail downsampling
        if count == 1 {
            let cgImage: CGImage?
            if let maxDim = maxPixelDimension {
                let opts: [CFString: Any] = [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true,
                    kCGImageSourceThumbnailMaxPixelSize: maxDim,
                    kCGImageSourceShouldCacheImmediately: true,
                ]
                cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, opts as CFDictionary)
            } else {
                let opts: [CFString: Any] = [
                    kCGImageSourceShouldCacheImmediately: true,
                ]
                cgImage = CGImageSourceCreateImageAtIndex(source, 0, opts as CFDictionary)
            }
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
        cache.setObject(Box(sequence), forKey: key(url: url, maxPixelDimension: maxPixelDimension), cost: max(approxBytes, 1024))
    }
}

/// Native SwiftUI image renderer that loads via ImageIO off the main thread,
/// caches decoded thumbnails in memory, and supports animated GIF/APNG/WebP/AVIF.
struct NativeImageView: View {
    let url: URL
    var paused: Bool = false
    var maxPixelDimension: Int? = nil
    var contentMode: ContentMode = .fit
    var onLoadedSize: ((CGSize) -> Void)? = nil

    @State private var sequence: DecodedImageSequence?
    @State private var frameIndex: Int = 0

    private var resolvedSequence: DecodedImageSequence? {
        sequence ?? ImageSequenceCache.shared.get(url: url, maxPixelDimension: maxPixelDimension)
    }

    var body: some View {
        Group {
            if let seq = resolvedSequence, !seq.frames.isEmpty {
                let safeIndex = paused ? 0 : (frameIndex % seq.frames.count)
                Image(nsImage: seq.frames[safeIndex])
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: contentMode)
            } else {
                ProgressView()
                    .controlSize(.small)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: url) {
            frameIndex = 0
            if let cached = ImageSequenceCache.shared.get(url: url, maxPixelDimension: maxPixelDimension) {
                sequence = cached
                onLoadedSize?(cached.pixelSize)
                return
            }
            let targetURL = url
            let maxDim = maxPixelDimension
            let loaded = await Task.detached(priority: .userInitiated) {
                DecodedImageSequence.load(url: targetURL, maxPixelDimension: maxDim)
            }.value
            guard !Task.isCancelled else { return }
            if let loaded {
                ImageSequenceCache.shared.set(loaded, url: targetURL, maxPixelDimension: maxDim)
                sequence = loaded
                onLoadedSize?(loaded.pixelSize)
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
