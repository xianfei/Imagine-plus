import AppKit
import Foundation
import Observation
import SwiftUI
import UniformTypeIdentifiers

enum UpdateCheckSource: Sendable {
    case automatic
    case settings
    case menu
}

enum UpdateCheckStatus: Equatable, Sendable {
    case idle
    case checking
    case upToDate
    case failed(String)
}

@MainActor
@Observable
final class AppStore {
    static let shared = AppStore()

    var tasks: [TaskItem] = []
    var activeCompareTaskID: String?
    var resizeOptions: ResizeOptions = ResizeOptions()
    var preferences: AppPreferences {
        didSet {
            persistPreferences()
        }
    }

    var isImporting: Bool = false
    var isSaving: Bool = false
    var isDropTargeted: Bool = false
    var toastMessage: String?

    var availableUpdate: UpdateInfo?
    var isUpdateSheetPresented: Bool = false
    var updateCheckStatus: UpdateCheckStatus = .idle

    var isCheckingForUpdates: Bool {
        updateCheckStatus == .checking
    }

    @ObservationIgnored private var runningJobs: [String: Task<Void, Never>] = [:]
    @ObservationIgnored private var toastDismissTask: Task<Void, Never>?
    @ObservationIgnored private static let preferencesKey = "imagine.mac.preferences.v1"

    var l10n: L10n {
        L10n(language: preferences.language)
    }

    var activeCompareTask: TaskItem? {
        guard let id = activeCompareTaskID else { return nil }
        return tasks.first(where: { $0.id == id })
    }

    var savableTasks: [TaskItem] {
        tasks.filter(\.isSavable)
    }

    var unsavedCount: Int {
        tasks.filter { $0.isSavable && !$0.saved }.count
    }

    var increasedCount: Int {
        tasks.filter(\.isSizeIncreased).count
    }

    var totalOriginalSize: UInt64 {
        tasks.reduce(0) { $0 + $1.image.size }
    }

    var totalOptimizedSize: UInt64 {
        tasks.reduce(0) { acc, task in
            acc + (task.optimized?.size ?? task.image.size)
        }
    }

    var totalSavedBytes: Int64 {
        Int64(totalOriginalSize) - Int64(totalOptimizedSize)
    }

    var totalSavingsRatio: Double {
        guard totalOriginalSize > 0 else { return 0 }
        return Double(totalSavedBytes) / Double(totalOriginalSize)
    }

    var completedCount: Int {
        tasks.filter { $0.status == .done || $0.status == .fail }.count
    }

    var activeTaskCount: Int {
        tasks.filter { $0.status == .pending || $0.status == .processing }.count
    }

    var isProcessingTasks: Bool {
        activeTaskCount > 0
    }

    var optimizationProgress: Double {
        guard !tasks.isEmpty else { return 0 }
        return Double(completedCount) / Double(tasks.count)
    }

    var maxConcurrency: Int {
        if preferences.concurrency > 0 {
            return max(1, preferences.concurrency)
        }
        return max(ProcessInfo.processInfo.activeProcessorCount - 1, 1)
    }

    private init() {
        if let data = UserDefaults.standard.data(forKey: Self.preferencesKey),
           let decoded = try? JSONDecoder().decode(AppPreferences.self, from: data)
        {
            self.preferences = decoded
        } else {
            self.preferences = AppPreferences()
        }
        RustBridge.cleanTmpDir()

        if ProcessInfo.processInfo.arguments.contains("--simulate-update") {
            simulateUpdate(presentSheet: true)
        } else if preferences.checkUpdates {
            Task { [weak self] in
                await self?.checkForUpdates(source: .automatic)
            }
        }
    }

    private func persistPreferences() {
        if let data = try? JSONEncoder().encode(preferences) {
            UserDefaults.standard.set(data, forKey: Self.preferencesKey)
        }
    }

    func showToast(_ message: String) {
        toastDismissTask?.cancel()
        withAnimation(.spring(duration: 0.3)) {
            toastMessage = message
        }
        toastDismissTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2.4))
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: 0.25)) {
                self?.toastMessage = nil
            }
        }
    }

    // MARK: - Importing

    func openFilesPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.allowedContentTypes = [
            .png, .jpeg, .webP, .gif, .heic, .bmp, .pdf, .rawImage, .folder,
            UTType("public.avif") ?? .image,
            UTType("public.heif") ?? .image,
        ]
        if panel.runModal() == .OK {
            importURLs(panel.urls)
        }
    }

    func openFolderPanel() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        if panel.runModal() == .OK {
            importURLs(panel.urls)
        }
    }

    func importURLs(_ urls: [URL]) {
        let paths = urls.map(\.path)
        guard !paths.isEmpty else { return }

        isImporting = true
        Task {
            defer { isImporting = false }
            do {
                let imported = try await RustBridge.importPaths(paths)
                guard !imported.isEmpty else { return }
                addImages(imported)
            } catch {
                showToast(error.localizedDescription)
            }
        }
    }

    private func addImages(_ images: [ImageFile]) {
        let existingIDs = Set(tasks.map(\.id))
        var added: [TaskItem] = []

        for image in images where !existingIDs.contains(image.id) {
            let options = initialOptions(for: image.ext, target: nil, isAnimated: image.isAnimated)
            added.append(TaskItem(id: image.id, image: image, options: options))
        }

        guard !added.isEmpty else { return }
        withAnimation(.spring(duration: 0.35, bounce: 0.15)) {
            tasks.append(contentsOf: added)
        }
        schedulePendingJobs()
    }

    private func initialOptions(
        for source: SupportedExt,
        target: SupportedExt?,
        isAnimated: Bool
    ) -> OptimizeOptions {
        let sourceDefault = preferences.defaults(for: source)
        let fallbackTarget: SupportedExt = (source == .bmp || source == .raw) ? .jpg : (source == .pdf ? .png : source)
        var exportExt = target ?? sourceDefault.exportExt ?? fallbackTarget
        if exportExt == .bmp || exportExt == .raw { exportExt = .jpg }
        if exportExt == .pdf { exportExt = .png }

        // Keep animated format if user hasn't explicitly overridden target and default would drop animation
        if target == nil, isAnimated, !exportExt.supportsAnimation {
            exportExt = source
        }

        var opts = preferences.defaults(for: exportExt)
        opts.exportExt = exportExt
        if preferences.matrixEnabled,
           let matrixVal = preferences.matrixValue(source: source, target: exportExt)
        {
            if exportExt.usesPalette {
                opts.color = matrixVal
            } else {
                opts.quality = matrixVal
            }
        }
        if resizeOptions.enabled {
            opts.resize = resizeOptions
        }
        if source == .pdf {
            opts.pdfDpi = preferences.pdfDpi
            opts.pdfWhiteBg = preferences.pdfWhiteBg
        }
        return opts
    }

    // MARK: - Task Mutations

    func updateOptions(for id: String, _ mutate: (inout OptimizeOptions) -> Void) {
        guard let idx = tasks.firstIndex(where: { $0.id == id }) else { return }
        mutate(&tasks[idx].options)
        markForReoptimize(at: idx)
    }

    func updateExportFormat(for id: String, target: SupportedExt, firstFrameOnly: Bool = false) {
        guard let idx = tasks.firstIndex(where: { $0.id == id }) else { return }
        let task = tasks[idx]
        var newOpts = initialOptions(for: task.image.ext, target: target, isAnimated: task.image.isAnimated)
        newOpts.firstFrameOnly = firstFrameOnly ? true : nil
        tasks[idx].options = newOpts
        markForReoptimize(at: idx)
    }

    func retryTask(id: String) {
        guard let idx = tasks.firstIndex(where: { $0.id == id }) else { return }
        markForReoptimize(at: idx)
    }

    func togglePreviewPaused(for id: String) {
        guard let idx = tasks.firstIndex(where: { $0.id == id }) else { return }
        tasks[idx].previewPaused.toggle()
    }

    func removeTask(id: String) {
        runningJobs[id]?.cancel()
        runningJobs.removeValue(forKey: id)
        if activeCompareTaskID == id {
            activeCompareTaskID = nil
        }
        withAnimation(.spring(duration: 0.28)) {
            tasks.removeAll { $0.id == id }
        }
        updateDockProgress()
        schedulePendingJobs()
    }

    func clearAllTasks() {
        for job in runningJobs.values {
            job.cancel()
        }
        runningJobs.removeAll()
        activeCompareTaskID = nil
        withAnimation(.spring(duration: 0.3)) {
            tasks.removeAll()
        }
        updateDockProgress()
    }

    func clearIncreasedTasks() {
        let toRemove = Set(tasks.filter(\.isSizeIncreased).map(\.id))
        for id in toRemove {
            runningJobs[id]?.cancel()
            runningJobs.removeValue(forKey: id)
            if activeCompareTaskID == id { activeCompareTaskID = nil }
        }
        withAnimation(.spring(duration: 0.28)) {
            tasks.removeAll { toRemove.contains($0.id) }
        }
        updateDockProgress()
    }

    func applyBatchResize(_ options: ResizeOptions) {
        resizeOptions = options
        for idx in tasks.indices {
            tasks[idx].options.resize = options.enabled ? options : nil
            markForReoptimize(at: idx, scheduleNow: false)
        }
        schedulePendingJobs()
    }

    func clearBatchResize() {
        resizeOptions.enabled = false
        for idx in tasks.indices {
            tasks[idx].options.resize = nil
            markForReoptimize(at: idx, scheduleNow: false)
        }
        schedulePendingJobs()
    }

    func applyDefaultsToAllTasks() {
        for idx in tasks.indices {
            let task = tasks[idx]
            tasks[idx].options = initialOptions(
                for: task.image.ext,
                target: nil,
                isAnimated: task.image.isAnimated
            )
            markForReoptimize(at: idx, scheduleNow: false)
        }
        schedulePendingJobs()
        showToast(l10n.t("Applied defaults to all tasks", "已将默认参数应用到全部任务"))
    }

    private func usesSDRMapping(_ task: TaskItem) -> Bool {
        let preserve = preferences.keep10bit && (task.exportExt == .heic || task.exportExt == .avif)
        return task.image.supportsHdr && !preserve
    }

    func reoptimizeSDRExports() {
        for idx in tasks.indices where usesSDRMapping(tasks[idx]) {
            markForReoptimize(at: idx, scheduleNow: false)
        }
        schedulePendingJobs()
    }

    func reoptimizeAllForGlobalSettings() {
        guard !tasks.isEmpty else { return }
        for idx in tasks.indices {
            markForReoptimize(at: idx, scheduleNow: false)
        }
        schedulePendingJobs()
    }

    private func markForReoptimize(at idx: Int, scheduleNow: Bool = true) {
        // A Rust call already on the worker queue cannot be cancelled. Keep its
        // slot until it returns. Revision checks discard the obsolete result.
        tasks[idx].revision += 1
        tasks[idx].status = .pending
        tasks[idx].optimized = nil
        tasks[idx].saved = false
        tasks[idx].errorMessage = nil

        if scheduleNow {
            schedulePendingJobs()
        }
    }

    // MARK: - Concurrency Scheduler

    private func schedulePendingJobs() {
        let limit = maxConcurrency
        while runningJobs.count < limit {
            let ready: (TaskItem) -> Bool = { $0.status == .pending && self.runningJobs[$0.id] == nil }
            let active = activeCompareTaskID.flatMap { id in tasks.firstIndex { $0.id == id && ready($0) } }
            guard let nextIdx = active ?? tasks.firstIndex(where: ready) else {
                break
            }
            let task = tasks[nextIdx]
            let revision = task.revision
            tasks[nextIdx].status = .processing

            var mutableOptions = task.options
            mutableOptions.keepMetadata = preferences.keepMetadata
            mutableOptions.progressive = preferences.progressive
            mutableOptions.keep10bit = preferences.keep10bit
            mutableOptions.vividHdr = usesSDRMapping(task) && preferences.vividHdr ? true : nil
            let options = mutableOptions
            let image = task.image
            let taskID = task.id

            let job = Task { [weak self] in
                do {
                    let result = try await RustBridge.optimize(image: image, options: options)
                    guard !Task.isCancelled else { return }
                    await MainActor.run {
                        self?.finishOptimization(id: taskID, revision: revision, result: .success(result))
                    }
                } catch {
                    guard !Task.isCancelled else { return }
                    await MainActor.run {
                        self?.finishOptimization(id: taskID, revision: revision, result: .failure(error))
                    }
                }
            }
            runningJobs[taskID] = job
        }
        updateDockProgress()
    }

    private func finishOptimization(id: String, revision: Int, result: Result<ImageFile, Error>) {
        runningJobs.removeValue(forKey: id)
        if let idx = tasks.firstIndex(where: { $0.id == id && $0.revision == revision }) {
            switch result {
            case .success(let optimized):
                if let sourcePreview = optimized.sourcePreviewUrl,
                   tasks[idx].image.previewUrl != sourcePreview
                {
                    tasks[idx].image.previewUrl = sourcePreview
                }
                tasks[idx].optimized = optimized
                tasks[idx].status = .done
                tasks[idx].errorMessage = nil
            case .failure(let error):
                tasks[idx].status = .fail
                tasks[idx].errorMessage = error.localizedDescription
            }
        }
        schedulePendingJobs()
    }

    // MARK: - Saving

    func saveTasks(_ targetTasks: [TaskItem], type: SaveType) {
        let savable = targetTasks.compactMap(\.optimized)
        guard !savable.isEmpty else { return }

        switch type {
        case .over, .newName:
            performBatchSave(images: savable, type: type, directory: nil)

        case .newDir:
            let panel = NSOpenPanel()
            panel.canChooseFiles = false
            panel.canChooseDirectories = true
            panel.canCreateDirectories = true
            panel.allowsMultipleSelection = false
            if panel.runModal() == .OK, let dir = panel.url {
                performBatchSave(images: savable, type: .newDir, directory: dir)
            }

        case .saveAs:
            guard let first = savable.first else { return }
            let panel = NSSavePanel()
            panel.nameFieldStringValue = RustBridge.suggestedFilename(
                originalName: first.originalName,
                targetExt: first.ext
            )
            panel.allowedContentTypes = [first.ext.utType]
            if panel.runModal() == .OK, let dest = panel.url {
                isSaving = true
                Task {
                    defer { isSaving = false }
                    do {
                        try await RustBridge.saveFile(image: first, destination: dest)
                        markSaved(ids: [first.id])
                        showToast("\(l10n.savedLabel): \(dest.lastPathComponent)")
                    } catch {
                        showToast(error.localizedDescription)
                    }
                }
            }
        }
    }

    private func performBatchSave(images: [ImageFile], type: SaveType, directory: URL?) {
        isSaving = true
        Task {
            defer { isSaving = false }
            do {
                let savedIDs = try await RustBridge.saveFiles(images: images, saveType: type, directory: directory)
                markSaved(ids: savedIDs)
                if let directory {
                    NSWorkspace.shared.open(directory)
                }
                showToast(
                    l10n.t(
                        "Saved \(savedIDs.count) image\(savedIDs.count == 1 ? "" : "s")",
                        "已保存 \(savedIDs.count) 张图片"
                    )
                )
            } catch {
                showToast(error.localizedDescription)
            }
        }
    }

    private func markSaved(ids: [String]) {
        let idSet = Set(ids)
        for idx in tasks.indices {
            if let optID = tasks[idx].optimized?.id, idSet.contains(optID) {
                tasks[idx].saved = true
            }
        }
    }

    func revealInFinder(task: TaskItem) {
        var url = URL(fileURLWithPath: task.image.originalName)
        if !FileManager.default.fileExists(atPath: url.path),
           task.image.ext == .pdf,
           let range = task.image.originalName.range(of: #"_p\d+(?=\.pdf$)"#, options: [.regularExpression, .caseInsensitive])
        {
            var restored = task.image.originalName
            restored.removeSubrange(range)
            url = URL(fileURLWithPath: restored)
        }
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    // MARK: - Updates

    func checkForUpdates(source: UpdateCheckSource) async {
        guard !isCheckingForUpdates else { return }
        updateCheckStatus = .checking

        guard let url = URL(string: "https://api.github.com/repos/xianfei/Imagine-plus/releases/latest") else {
            updateCheckStatus = .idle
            return
        }
        var request = URLRequest(url: url)
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 12

        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            guard let http = response as? HTTPURLResponse, (200...299).contains(http.statusCode) else {
                let errMsg = l10n.t("Unable to check for updates", "暂时无法检查更新")
                updateCheckStatus = .failed(errMsg)
                if source == .menu {
                    presentUpdateAlert(title: errMsg, message: "")
                }
                return
            }

            struct GitHubRelease: Decodable {
                let tag_name: String
                let name: String?
                let body: String?
                let html_url: String
                let published_at: String?
            }

            let release = try JSONDecoder().decode(GitHubRelease.self, from: data)
            let latest = release.tag_name.trimmingCharacters(in: CharacterSet(charactersIn: "vV"))
            if Self.isVersion(latest, newerThan: UpdateInfo.currentAppVersion),
               let releaseURL = URL(string: release.html_url)
            {
                let dateStr = release.published_at.map { String($0.prefix(10)) }
                availableUpdate = UpdateInfo(
                    version: latest,
                    title: (release.name?.isEmpty == false ? release.name! : "Imagine+ v\(latest)"),
                    notes: release.body?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "",
                    releaseURL: releaseURL,
                    publishedDate: dateStr,
                    isSimulated: false
                )
                updateCheckStatus = .idle
                if source != .automatic {
                    NSApp.windows.first(where: { $0.canBecomeMain })?.makeKeyAndOrderFront(nil)
                    isUpdateSheetPresented = true
                }
            } else {
                updateCheckStatus = .upToDate
                if source == .menu {
                    presentUpdateAlert(
                        title: l10n.upToDateToast,
                        message: l10n.t(
                            "Imagine+ v\(UpdateInfo.currentAppVersion) is currently the newest version available.",
                            "Imagine+ v\(UpdateInfo.currentAppVersion) 已经是当前最新版本。"
                        )
                    )
                }
            }
        } catch {
            let errMsg = l10n.t("Check failed, please try again later", "检查更新失败，请稍后重试")
            updateCheckStatus = .failed(errMsg)
            if source == .menu {
                presentUpdateAlert(title: errMsg, message: error.localizedDescription)
            }
        }
    }

    private func presentUpdateAlert(title: String, message: String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.alertStyle = .informational
        alert.addButton(withTitle: l10n.done)
        alert.runModal()
    }

    func simulateUpdate(presentSheet: Bool = true) {
        let notes = l10n.isChinese
            ? """
            • 全新 macOS 原生 SwiftUI 界面，全面采用 Liquid Glass 液态玻璃设计语言
            • 复用高性能 Rust 压缩核心（MozJPEG / ImageQuant / WebP / AVIF / HEIC）
            • 优化大规模图片网格滚动性能，内置内存缩略图缓存与原生动图播放
            • 升级单图分屏对比器，支持无级缩放、背景材质切换与实时调参
            • 完整支持输入→输出压缩比矩阵与自定义关闭窗口行为
            """
            : """
            • Brand-new native macOS SwiftUI interface crafted with Liquid Glass design
            • Powered by the shared native Rust codec core (MozJPEG / ImageQuant / WebP / AVIF / HEIC)
            • Silky-smooth image grid scrolling with in-memory thumbnail caching & animated playback
            • Enhanced split-screen comparison viewer with smooth zoom, backdrops, and live controls
            • Full Input → Output quality matrix and customizable window close behavior
            """

        availableUpdate = UpdateInfo(
            version: "0.14.0",
            title: "Imagine+ v0.14.0",
            notes: notes,
            releaseURL: URL(string: "https://github.com/xianfei/Imagine-plus/releases")!,
            publishedDate: "2026-12-19",
            isSimulated: true
        )
        if presentSheet {
            isUpdateSheetPresented = true
        }
    }

    func openUpdateDownloadPage() {
        guard let url = availableUpdate?.releaseURL else { return }
        NSWorkspace.shared.open(url)
        isUpdateSheetPresented = false
    }

    private static func isVersion(_ remote: String, newerThan local: String) -> Bool {
        let r = remote.split(separator: ".").map { Int($0) ?? 0 }
        let l = local.split(separator: ".").map { Int($0) ?? 0 }
        let count = max(r.count, l.count)
        for i in 0..<count {
            let rv = i < r.count ? r[i] : 0
            let lv = i < l.count ? l[i] : 0
            if rv != lv { return rv > lv }
        }
        return false
    }

    // MARK: - Dock Progress

    @ObservationIgnored private var dockProgressIndicator: NSProgressIndicator?

    private func updateDockProgress() {
        let total = tasks.count
        guard isProcessingTasks, total > 0 else {
            if dockProgressIndicator != nil {
                dockProgressIndicator = nil
                NSApp.dockTile.contentView = nil
                NSApp.dockTile.badgeLabel = nil
                NSApp.dockTile.display()
            }
            return
        }

        if dockProgressIndicator == nil {
            let tileSize = NSApp.dockTile.size
            let container = NSView(frame: NSRect(origin: .zero, size: tileSize))
            let iconView = NSImageView(frame: NSRect(origin: .zero, size: tileSize))
            iconView.image = NSApp.applicationIconImage
            container.addSubview(iconView)

            let barHeight: CGFloat = 14
            let barMargin: CGFloat = 10
            let bar = NSProgressIndicator(
                frame: NSRect(
                    x: barMargin,
                    y: 12,
                    width: tileSize.width - barMargin * 2,
                    height: barHeight
                )
            )
            bar.style = .bar
            bar.isIndeterminate = false
            bar.minValue = 0
            bar.maxValue = 1
            container.addSubview(bar)

            NSApp.dockTile.contentView = container
            dockProgressIndicator = bar
        }

        dockProgressIndicator?.doubleValue = optimizationProgress
        NSApp.dockTile.badgeLabel = nil
        NSApp.dockTile.display()
    }
}
