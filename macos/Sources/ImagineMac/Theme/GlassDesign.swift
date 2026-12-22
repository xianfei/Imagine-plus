import AppKit
import SwiftUI

extension SupportedExt {
    var accentColor: Color {
        switch self {
        case .png: return Color(red: 0.22, green: 0.58, blue: 0.98)
        case .jpg: return Color(red: 0.96, green: 0.56, blue: 0.20)
        case .webp: return Color(red: 0.20, green: 0.78, blue: 0.56)
        case .avif: return Color(red: 0.64, green: 0.42, blue: 0.98)
        case .heic: return Color(red: 0.95, green: 0.36, blue: 0.58)
        case .gif: return Color(red: 0.92, green: 0.74, blue: 0.18)
        case .bmp: return Color(red: 0.54, green: 0.60, blue: 0.70)
        case .pdf: return Color(red: 0.88, green: 0.28, blue: 0.28)
        case .raw: return Color(red: 0.36, green: 0.68, blue: 0.88)
        }
    }
}

/// Ambient liquid-glass friendly canvas backdrop that gives `.glassEffect` rich
/// subtle specular depth in both Light and Dark mode without overpowering photos.
struct LiquidCanvasBackground: View {
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        ZStack {
            if colorScheme == .dark {
                LinearGradient(
                    colors: [
                        Color(red: 0.08, green: 0.09, blue: 0.13),
                        Color(red: 0.06, green: 0.07, blue: 0.10),
                    ],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )

                RadialGradient(
                    colors: [
                        Color(red: 0.22, green: 0.46, blue: 0.96).opacity(0.22),
                        .clear,
                    ],
                    center: .topLeading,
                    startRadius: 20,
                    endRadius: 560
                )

                RadialGradient(
                    colors: [
                        Color(red: 0.60, green: 0.32, blue: 0.92).opacity(0.16),
                        .clear,
                    ],
                    center: .bottomTrailing,
                    startRadius: 30,
                    endRadius: 620
                )
            } else {
                LinearGradient(
                    colors: [
                        Color(red: 0.94, green: 0.96, blue: 0.99),
                        Color(red: 0.97, green: 0.96, blue: 0.99),
                    ],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )

                RadialGradient(
                    colors: [
                        Color(red: 0.36, green: 0.66, blue: 1.0).opacity(0.18),
                        .clear,
                    ],
                    center: .topLeading,
                    startRadius: 10,
                    endRadius: 540
                )

                RadialGradient(
                    colors: [
                        Color(red: 0.78, green: 0.48, blue: 0.98).opacity(0.14),
                        .clear,
                    ],
                    center: .bottomTrailing,
                    startRadius: 20,
                    endRadius: 580
                )
            }
        }
        .ignoresSafeArea()
    }
}

/// Fast, 100% opaque GPU-tiled checkerboard backed by a tiny cached `NSImage`
/// pattern (avoids re-running SwiftUI Canvas loops across scrolling grid cards).
struct CheckerboardView: View {
    var tileSize: CGFloat = 10
    var lightColor: NSColor = NSColor(white: 0.96, alpha: 1.0)
    var darkColor: NSColor = NSColor(white: 0.89, alpha: 1.0)

    private static let patternCache = NSCache<NSString, NSImage>()

    private var patternImage: NSImage {
        let key = "\(Int(tileSize))-\(lightColor.description)-\(darkColor.description)" as NSString
        if let cached = Self.patternCache.object(forKey: key) {
            return cached
        }
        let side = max(tileSize * 2, 4)
        let img = NSImage(size: NSSize(width: side, height: side))
        img.lockFocus()
        lightColor.setFill()
        NSBezierPath.fill(NSRect(x: 0, y: 0, width: side, height: side))
        darkColor.setFill()
        NSBezierPath.fill(NSRect(x: 0, y: 0, width: tileSize, height: tileSize))
        NSBezierPath.fill(NSRect(x: tileSize, y: tileSize, width: tileSize, height: tileSize))
        img.unlockFocus()
        Self.patternCache.setObject(img, forKey: key)
        return img
    }

    var body: some View {
        Image(nsImage: patternImage)
            .resizable(resizingMode: .tile)
    }
}
