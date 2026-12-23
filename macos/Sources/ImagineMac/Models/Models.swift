import Foundation
import UniformTypeIdentifiers

enum SupportedExt: String, Codable, CaseIterable, Identifiable, Sendable {
    case jpg
    case png
    case webp
    case gif
    case avif
    case heic
    case bmp
    case pdf
    case raw

    var id: String { rawValue }

    var displayName: String {
        switch self {
        case .jpg: return "JPEG"
        case .png: return "PNG"
        case .webp: return "WebP"
        case .gif: return "GIF"
        case .avif: return "AVIF"
        case .heic: return "HEIC"
        case .bmp: return "BMP"
        case .pdf: return "PDF"
        case .raw: return "RAW"
        }
    }

    /// Formats available as export targets (BMP converts to JPEG by default).
    static let exportable: [SupportedExt] = [.jpg, .png, .webp, .gif, .avif, .heic]

    /// Formats using palette quantization (`colors` 2...256) instead of `quality` (10...100).
    var usesPalette: Bool {
        self == .png || self == .gif
    }

    var supportsAnimation: Bool {
        self == .png || self == .gif || self == .webp || self == .avif
    }

    var utType: UTType {
        switch self {
        case .jpg: return .jpeg
        case .png: return .png
        case .webp: return .webP
        case .gif: return .gif
        case .avif: return UTType("public.avif") ?? .image
        case .heic: return .heic
        case .bmp: return .bmp
        case .pdf: return .pdf
        case .raw: return .rawImage
        }
    }
}

enum ResizeMode: String, Codable, CaseIterable, Identifiable, Sendable {
    case longEdge = "LONG_EDGE"
    case shortEdge = "SHORT_EDGE"
    case scale = "SCALE"

    var id: String { rawValue }

    var defaultValue: Int {
        switch self {
        case .longEdge: return 1920
        case .shortEdge: return 1080
        case .scale: return 50
        }
    }

    var range: ClosedRange<Int> {
        switch self {
        case .longEdge, .shortEdge: return 100...4000
        case .scale: return 1...200
        }
    }

    var step: Int {
        self == .scale ? 1 : 10
    }

    var unit: String {
        self == .scale ? "%" : "px"
    }
}

struct ResizeOptions: Codable, Equatable, Sendable {
    var enabled: Bool = false
    var mode: ResizeMode = .longEdge
    var value: Int = 1920
}

struct ImageFile: Codable, Equatable, Sendable {
    let id: String
    var url: String
    let size: UInt64
    let ext: SupportedExt
    let originalName: String
    var sourcePreviewUrl: String?
    var previewUrl: String?
    var posterUrl: String?
    let pageIndex: Int?
    let pageCount: Int?
    var pdfPagePoints: [Float]?
    let sourceId: String?
    let sourcePath: String?
    var isHdr: Bool?

    var supportsHdr: Bool {
        isHdr == true || ext == .raw
    }

    var displayFileURL: URL {
        // macOS ImageIO decodes HEIC/HEIF natively with full 10-bit/HDR/GainMap support.
        if ext == .heic {
            return URL(fileURLWithPath: url)
        }
        return URL(fileURLWithPath: previewUrl ?? url)
    }

    var rawFileURL: URL {
        URL(fileURLWithPath: url)
    }

    var posterFileURL: URL? {
        posterUrl.map { URL(fileURLWithPath: $0) }
    }

    var fileName: String {
        URL(fileURLWithPath: originalName).lastPathComponent
    }

    var isAnimated: Bool {
        posterUrl != nil
    }
}

struct OptimizeOptions: Codable, Equatable, Sendable {
    var color: Int?
    var quality: Int?
    var exportExt: SupportedExt?
    var keepMetadata: Bool?
    var progressive: Bool?
    var keep10bit: Bool?
    var vividHdr: Bool?
    var resize: ResizeOptions?
    var firstFrameOnly: Bool?
    var pdfDpi: Int?
    var pdfWhiteBg: Bool?

    static func factoryDefault(for ext: SupportedExt) -> OptimizeOptions {
        switch ext {
        case .jpg, .webp, .heic:
            return OptimizeOptions(quality: 80, exportExt: ext)
        case .avif:
            return OptimizeOptions(quality: 50, exportExt: ext)
        case .png, .gif:
            return OptimizeOptions(color: 128, exportExt: ext)
        case .bmp:
            return OptimizeOptions(quality: 80, exportExt: .jpg)
        case .pdf:
            return OptimizeOptions(color: 128, exportExt: .png)
        case .raw:
            return OptimizeOptions(quality: 80, exportExt: .jpg)
        }
    }
}

enum TaskStatus: String, Sendable, Equatable {
    case pending
    case processing
    case done
    case fail
}

struct TaskItem: Identifiable, Equatable, Sendable {
    let id: String
    var image: ImageFile
    var options: OptimizeOptions
    var optimized: ImageFile?
    var status: TaskStatus = .pending
    var saved: Bool = false
    var previewPaused: Bool = false
    var errorMessage: String?
    var revision: Int = 0

    var exportExt: SupportedExt {
        if let configured = options.exportExt {
            if configured == .bmp || configured == .raw { return .jpg }
            if configured == .pdf { return .png }
            return configured
        }
        switch image.ext {
        case .bmp, .raw: return .jpg
        case .pdf: return .png
        default: return image.ext
        }
    }

    var isSavable: Bool {
        status == .done && optimized != nil
    }

    var isSizeIncreased: Bool {
        guard let optimized else { return false }
        return optimized.size >= image.size
    }

    var savingsRatio: Double? {
        guard let optimized, image.size > 0 else { return nil }
        let diff = Double(Int64(image.size) - Int64(optimized.size))
        return diff / Double(image.size)
    }

    var displayImage: ImageFile {
        optimized ?? image
    }

    var supportsHdrPreview: Bool {
        image.supportsHdr || (optimized?.supportsHdr ?? false)
    }
}

enum SaveType: String, Codable, Sendable {
    case over = "OVER"
    case newName = "NEW_NAME"
    case newDir = "NEW_DIR"
    case saveAs = "SAVE_AS"
}

enum AppLanguage: String, CaseIterable, Identifiable, Codable, Sendable {
    case auto
    case en
    case zhCN = "zh-CN"

    var id: String { rawValue }

    var label: String {
        switch self {
        case .auto: return "System / 跟随系统"
        case .en: return "English"
        case .zhCN: return "简体中文"
        }
    }
}

enum CloseButtonBehavior: String, CaseIterable, Identifiable, Codable, Sendable {
    case quitApp
    case closeWindow

    var id: String { rawValue }
}

struct AppPreferences: Codable, Equatable, Sendable {
    var language: AppLanguage = .auto
    var closeBehavior: CloseButtonBehavior = .quitApp
    var concurrency: Int = 0 // 0 = auto (cores - 1)
    var keepMetadata: Bool = true
    var progressive: Bool = true
    var keep10bit: Bool = true
    var vividHdr: Bool = false
    var hdrPreview: Bool = true
    var showOutputTotal: Bool = true
    var checkUpdates: Bool = true
    var matrixEnabled: Bool = false
    var qualityMatrix: [String: [String: Int]] = [:]
    var pdfDpi: Int = 150
    var pdfWhiteBg: Bool = true
    var defaultOptions: [String: OptimizeOptions] = Self.factoryDefaultOptions()

    static func factoryDefaultOptions() -> [String: OptimizeOptions] {
        var map: [String: OptimizeOptions] = [:]
        for ext in SupportedExt.allCases {
            map[ext.rawValue] = OptimizeOptions.factoryDefault(for: ext)
        }
        return map
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        language = try c.decodeIfPresent(AppLanguage.self, forKey: .language) ?? .auto
        closeBehavior = try c.decodeIfPresent(CloseButtonBehavior.self, forKey: .closeBehavior) ?? .quitApp
        concurrency = try c.decodeIfPresent(Int.self, forKey: .concurrency) ?? 0
        keepMetadata = try c.decodeIfPresent(Bool.self, forKey: .keepMetadata) ?? true
        progressive = try c.decodeIfPresent(Bool.self, forKey: .progressive) ?? true
        keep10bit = try c.decodeIfPresent(Bool.self, forKey: .keep10bit) ?? true
        vividHdr = try c.decodeIfPresent(Bool.self, forKey: .vividHdr) ?? false
        hdrPreview = try c.decodeIfPresent(Bool.self, forKey: .hdrPreview) ?? true
        showOutputTotal = try c.decodeIfPresent(Bool.self, forKey: .showOutputTotal) ?? true
        checkUpdates = try c.decodeIfPresent(Bool.self, forKey: .checkUpdates) ?? true
        matrixEnabled = try c.decodeIfPresent(Bool.self, forKey: .matrixEnabled) ?? false
        qualityMatrix = try c.decodeIfPresent([String: [String: Int]].self, forKey: .qualityMatrix) ?? [:]
        pdfDpi = try c.decodeIfPresent(Int.self, forKey: .pdfDpi) ?? 150
        pdfWhiteBg = try c.decodeIfPresent(Bool.self, forKey: .pdfWhiteBg) ?? true
        defaultOptions = try c.decodeIfPresent([String: OptimizeOptions].self, forKey: .defaultOptions)
            ?? Self.factoryDefaultOptions()
    }

    func defaults(for ext: SupportedExt) -> OptimizeOptions {
        defaultOptions[ext.rawValue] ?? OptimizeOptions.factoryDefault(for: ext)
    }

    mutating func setDefaults(_ options: OptimizeOptions, for ext: SupportedExt) {
        defaultOptions[ext.rawValue] = options
    }

    func matrixValue(source: SupportedExt, target: SupportedExt) -> Int? {
        qualityMatrix[source.rawValue]?[target.rawValue]
    }

    mutating func setMatrixValue(_ value: Int?, source: SupportedExt, target: SupportedExt) {
        var row = qualityMatrix[source.rawValue] ?? [:]
        if let value {
            row[target.rawValue] = value
        } else {
            row.removeValue(forKey: target.rawValue)
        }
        if row.isEmpty {
            qualityMatrix.removeValue(forKey: source.rawValue)
        } else {
            qualityMatrix[source.rawValue] = row
        }
    }
}

enum ViewerStage: String, CaseIterable, Identifiable {
    case before
    case after
    case compare

    var id: String { rawValue }
}

enum ViewerBackdrop: String, CaseIterable, Identifiable {
    case checkerboard
    case mesh
    case dark
    case light
    case slate
    case ruby
    case cobalt

    var id: String { rawValue }
}

struct UpdateInfo: Equatable, Sendable {
    let version: String
    let title: String
    let notes: String
    let releaseURL: URL
    let publishedDate: String?
    let isSimulated: Bool

    static let currentAppVersion: String = {
        (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.13.0"
    }()
}

func formatByteCount(_ bytes: UInt64) -> String {
    let formatter = ByteCountFormatter()
    formatter.countStyle = .file
    formatter.allowedUnits = [.useBytes, .useKB, .useMB, .useGB]
    return formatter.string(fromByteCount: Int64(bytes))
}
