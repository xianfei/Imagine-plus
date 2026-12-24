import Foundation

struct L10n: Sendable {
    let isChinese: Bool

    init(language: AppLanguage) {
        switch language {
        case .en:
            self.isChinese = false
        case .zhCN:
            self.isChinese = true
        case .auto:
            let preferred = Locale.preferredLanguages.first?.lowercased() ?? "en"
            self.isChinese = preferred.hasPrefix("zh")
        }
    }

    func t(_ en: String, _ zh: String) -> String {
        isChinese ? zh : en
    }

    var addImages: String { t("Add", "添加") }
    var addFiles: String { t("Add Images…", "添加图片…") }
    var addFolder: String { t("Add Folder…", "添加文件夹…") }
    var saveAll: String { t("Save", "保存") }
    var saveOverwrite: String { t("Save & Overwrite", "保存并覆盖原图") }
    var saveNewName: String { t("Save with New Name", "保存为新文件名") }
    var saveNewDir: String { t("Save to Folder…", "保存到指定目录…") }
    var saveAs: String { t("Save As…", "另存为…") }
    var clear: String { t("Clear", "清空") }
    var clearAll: String { t("Clear All", "清空全部") }
    var clearIncreased: String { t("Clear Larger", "移除变大项") }
    var resize: String { t("Resize", "缩放") }
    var resizeApply: String { t("Apply to All", "应用到全部") }
    var resizeClear: String { t("Reset", "重置") }
    var resizeLongEdge: String { t("Long Edge", "按长边") }
    var resizeShortEdge: String { t("Short Edge", "按短边") }
    var resizeScale: String { t("Scale", "按比例") }
    var settings: String { t("Settings", "设置") }
    var quality: String { t("Quality", "画质") }
    var colors: String { t("Colors", "色彩数") }
    var original: String { t("Original", "原图") }
    var optimized: String { t("Optimized", "压缩后") }
    var splitCompare: String { t("Compare", "分屏对比") }
    var dropTitle: String { t("Drop images or folders here", "拖拽图片或文件夹到这里") }
    var dropSubtitle: String {
        t(
            "Supports PNG, JPEG, WebP, AVIF, HEIC, GIF, BMP, PDF & RAW",
            "支持 PNG、JPEG、WebP、AVIF、HEIC、GIF、BMP、PDF、RAW"
        )
    }
    var dropActiveTitle: String { t("Release to Optimize", "松开立即压缩") }
    var importingBusy: String { t("Importing images…", "正在导入图片…") }
    var savingBusy: String { t("Saving optimized files…", "正在保存文件…") }
    var savedLabel: String { t("Saved", "已保存") }
    var retry: String { t("Retry", "重试") }
    var inspect: String { t("Inspect & Compare", "预览对比") }
    var remove: String { t("Remove", "移除") }
    var revealOriginal: String { t("Reveal in Finder", "在访达中显示") }
    var firstFrameOnly: String { t("First Frame Only", "仅首帧") }
    var keepAnimation: String { t("Keep Animation", "保留动图") }
    var animated: String { t("ANIM", "动图") }
    var resizedTag: String { t("RESIZED", "已缩放") }
    var savedTotal: String { t("Saved", "共节省") }
    var filesLabel: String { t("files", "张图片") }
    var processingProgress: String { t("Processing", "处理中") }
    var generalTab: String { t("General", "通用") }
    var formatsTab: String { t("Default Formats", "默认格式") }
    var languageLabel: String { t("Language", "界面语言") }
    var closeBehaviorLabel: String { t("When Closing Window", "点击关闭按钮时") }
    var closeBehaviorQuit: String { t("Quit Application", "退出程序") }
    var closeBehaviorWindow: String { t("Close Window Only", "仅关闭窗口") }
    var concurrencyLabel: String { t("Max Concurrency", "最大并发数") }
    var autoLabel: String { t("Auto", "自动") }
    var keepMetadataLabel: String { t("Preserve EXIF & ICC Metadata", "保留 EXIF 与 ICC 色彩配置") }
    var progressiveLabel: String { t("Progressive JPEG Encoding", "渐进式 JPEG 编码") }
    var keep10bitLabel: String { t("Preserve 10-bit Output (AVIF / HEIC)", "高位深源图保留 10-bit 输出（AVIF / HEIC）") }
    var hdrMappingLabel: String { t("HDR / RAW to SDR", "HDR / RAW 转 SDR") }
    var hdrNatural: String { t("Natural highlights", "自然高光") }
    var hdrVivid: String { t("Preserve more highlight color", "保留更多高光色彩") }
    var hdrNaturalHint: String {
        t("Highlights fade gently to white. Try this for sunsets and backlit portraits.", "亮部柔和地过渡到白色，适合日落和逆光人像。")
    }
    var hdrVividHint: String {
        t("Bright areas keep more color. Try this for vivid skies, neon signs and stage lights.", "亮部保留更多原有色彩，适合晚霞、霓虹灯和舞台灯光。")
    }
    var hdrPreviewLabel: String { t("Enable HDR Preview (EDR)", "启用软件内 HDR 预览（EDR）") }
    var showSummaryLabel: String { t("Show Floating Savings Bar", "显示底部体积统计胶囊") }
    var checkUpdatesOnLaunch: String { t("Check for Updates Automatically", "启动时自动检查更新") }
    var checkForUpdatesNow: String { t("Check for Updates…", "检查更新…") }
    var checkingUpdates: String { t("Checking…", "正在检查…") }
    var upToDateToast: String { t("You're up to date", "当前已是最新版本") }
    var updateAvailableTitle: String { t("New Version Available", "发现新版本") }
    var updateBadgeLabel: String { t("Update", "有新版本") }
    var releaseNotesTitle: String { t("What's New", "更新内容") }
    var downloadUpdate: String { t("Download Update", "前往下载") }
    var remindLater: String { t("Later", "稍后提醒") }
    var simulatedTag: String { t("Simulated Preview", "模拟预览") }
    var formatMappingDesc: String {
        t(
            "Default output format for each input type. Animated inputs keep animation when exporting to GIF, PNG, WebP or AVIF.",
            "每种输入格式默认转换到的输出格式。动图导出为 GIF、PNG、WebP 或 AVIF 可保留动画。"
        )
    }
    var outputParamsTitle: String { t("Output", "输出参数") }
    var qualityMatrixToggle: String { t("Set quality by input → output format (Matrix Mode)", "按输入和输出格式设置质量（矩阵模式）") }
    var qualityMatrixHint: String {
        t(
            "Leave empty to inherit the output format default. PNG/GIF: 2–256 colors; others: 10–100% quality.",
            "留空沿用该输出格式的默认值。PNG 和 GIF 可填 2–256 种颜色，其他格式可填 10–100% 质量。"
        )
    }
    var inputFormatCol: String { t("Input", "输入格式") }
    var clearMatrix: String { t("Clear Matrix", "清空矩阵") }
    var applyDefaultsToAll: String { t("Apply Defaults to Existing Tasks", "将默认参数应用到当前列表") }
    var restoreFactory: String { t("Reset This Tab", "恢复本页默认值") }
    var targetFormat: String { t("Output Format", "目标格式") }
    var unsavedQuitTitle: String { t("Unsaved Optimized Images", "有未保存的压缩图片") }
    var unsavedQuitMessage: String {
        t(
            "Some optimized images haven't been saved yet. Quit anyway?",
            "仍有压缩完成的图片尚未保存，确定要退出吗？"
        )
    }
    var quitAnyway: String { t("Quit", "仍然退出") }
    var cancel: String { t("Cancel", "取消") }
    var done: String { t("Done", "完成") }
    var back: String { t("Back", "返回") }
    var fitToView: String { t("Fit", "适应") }
    var actualSize: String { t("1:1", "1:1") }
    var pdfSettingsTitle: String { t("PDF page rendering", "PDF 页面渲染") }
    var pdfRange: String { t("Custom resolution (36–600 PPI)", "自定义分辨率（36–600 PPI）") }
    var pdfSettingsDesc: String {
        t(
            "Higher resolutions capture more detail and use more memory. Apply defaults below to reprocess the current list.",
            "分辨率越高，细节越丰富，内存占用也越大。点击下方应用按钮可重新处理当前列表。"
        )
    }
    var pdfDpiLabel: String { t("Render Resolution", "渲染分辨率") }
    var pdfDpiCustom: String { t("Custom", "自定义") }
    var pdfWhiteBgLabel: String { t("Fill transparent pages with white background", "为透明背景 PDF 填充白色底色") }
}
