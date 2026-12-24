import AppKit
import SwiftUI

struct CompareSheetView: View {
    let task: TaskItem
    @Environment(AppStore.self) private var store

    @State private var stage: ViewerStage = .compare
    @State private var backdrop: ViewerBackdrop = .mesh
    @State private var zoom: CGFloat = 1.0
    @State private var baseMagnification: CGFloat = 1.0
    @State private var offset: CGSize = .zero
    @State private var dragStartOffset: CGSize = .zero
    @State private var splitRatio: CGFloat = 0.5
    @State private var imagePixelSize: CGSize = .zero
    @State private var viewportSize: CGSize = .zero
    @State private var failedSource: SourceKey?
    @State private var sourcePreview: (key: SourceKey, url: URL)?
    private struct SourceKey: Equatable {
        let id: String
        let dpi: Int?
        let white: Bool?
        let resize: ResizeOptions?
    }
    private var sourceKey: SourceKey {
        let pdf = task.image.ext == .pdf
        return SourceKey(id: task.image.id, dpi: pdf ? task.options.pdfDpi : nil,
                         white: pdf ? task.options.pdfWhiteBg : nil, resize: pdf ? task.options.resize : nil)
    }
    private var viewerDimension: Int? {
        // For stills, request original pixels only when inspecting at 1:1.
        hasAutoFitted && zoom >= 1 && !task.image.isAnimated ? nil : 4096
    }
    @State private var hasAutoFitted: Bool = false

    @State private var draftSliderValue: Double = 80
    @State private var isDraggingSlider: Bool = false
    @State private var isHoveringDivider: Bool = false
    @State private var scrollMonitor: Any?

    @Namespace private var dockGlassNS

    private let minZoom: CGFloat = 0.125
    private let maxZoom: CGFloat = 16.0

    private var l10n: L10n { store.l10n }
    private var exportExt: SupportedExt { task.exportExt }
    private var isPalette: Bool { exportExt.usesPalette }

    private var currentMetricValue: Double {
        isPalette
            ? Double(task.options.color ?? 128)
            : Double(task.options.quality ?? exportExt.defaultQuality)
    }

    var body: some View {
        ZStack {
            backdropLayer
                .ignoresSafeArea()

            // Main interactive canvas
            GeometryReader { geo in
                ZStack {
                    imageCanvas(in: geo.size)
                }
                .frame(width: geo.size.width, height: geo.size.height)
                .contentShape(Rectangle())
                .gesture(panGesture)
                .gesture(pinchGesture)
                .onAppear {
                    viewportSize = geo.size
                    if !hasAutoFitted {
                        fitToViewport()
                    }
                }
                .onChange(of: geo.size) { _, newSize in
                    viewportSize = newSize
                    if !hasAutoFitted {
                        fitToViewport()
                    }
                }
            }

            // The split clip and drag gestures use physical image coordinates.
            .environment(\.layoutDirection, .leftToRight)

            // Floating Liquid Glass top bar + bottom dock
            VStack {
                topBar
                Spacer()
                bottomDock
            }
            .padding(18)
        }
        .onAppear {
            draftSliderValue = currentMetricValue
            if task.optimized == nil {
                stage = .before
            }
            installScrollWheelMonitor()
        }
        .onDisappear {
            if let scrollMonitor {
                NSEvent.removeMonitor(scrollMonitor)
                self.scrollMonitor = nil
            }
            if isHoveringDivider {
                isHoveringDivider = false
                NSCursor.pop()
            }
        }
        .task(id: sourceKey) {
            guard task.image.ext == .raw || task.image.ext == .pdf else { return }
            let key = sourceKey
            failedSource = nil
            do {
                let url = try await RustBridge.sourcePreview(image: task.image, options: task.options)
                guard !Task.isCancelled else { return }
                sourcePreview = (key, url)
            } catch {
                if !Task.isCancelled {
                    failedSource = key
                    store.showToast(error.localizedDescription)
                }
            }
        }
        .onChange(of: task.options) { _, _ in
            if !isDraggingSlider {
                draftSliderValue = currentMetricValue
            }
        }
        .onKeyPress(.escape) {
            store.activeCompareTaskID = nil
            return .handled
        }
    }

    // MARK: - Backdrop

    @ViewBuilder
    private var backdropLayer: some View {
        switch backdrop {
        case .checkerboard:
            CheckerboardView(tileSize: 12)
        case .mesh:
            LiquidCanvasBackground()
        case .dark:
            Color(red: 0.08, green: 0.08, blue: 0.10)
        case .light:
            Color(red: 0.96, green: 0.96, blue: 0.98)
        case .slate:
            Color(red: 0.22, green: 0.25, blue: 0.30)
        case .ruby:
            Color(red: 0.56, green: 0.16, blue: 0.22)
        case .cobalt:
            Color(red: 0.12, green: 0.28, blue: 0.54)
        }
    }

    // MARK: - Image Canvas & Split Comparison

    private func imageCanvas(in containerSize: CGSize) -> some View {
        let sourceURL = sourcePreview?.key == sourceKey ? sourcePreview?.url : nil
        let beforeURL = sourceURL ?? (task.previewPaused
            ? (task.image.posterFileURL ?? task.image.displayFileURL)
            : task.image.displayFileURL)
        let afterFile = task.optimized ?? task.image
        let afterURL = task.optimized == nil ? beforeURL : task.previewPaused
            ? (afterFile.posterFileURL ?? afterFile.displayFileURL)
            : afterFile.displayFileURL

        let displayWidth = max(imagePixelSize.width, 320) * zoom
        let displayHeight = max(imagePixelSize.height, 240) * zoom

        let requiresSource = (task.image.ext == .pdf || task.image.ext == .raw)
            && (stage != .after || task.optimized == nil)
        let waitingForSource = requiresSource && sourceURL == nil
        return ZStack {
            if waitingForSource {
                if failedSource == sourceKey {
                    Image(systemName: "photo.badge.exclamationmark")
                }
            } else {
                switch stage {
                case .before:
                    NativeImageView(
                        url: beforeURL,
                        paused: task.previewPaused,
                        maxPixelDimension: viewerDimension,
                        hdrEnabled: task.image.supportsHdr && store.preferences.hdrPreview,
                        dynamicRange: .high,
                        highPriority: true,
                        contentMode: .fit,
                        onLoadedSize: handleImageLoaded
                    )
                    .frame(width: displayWidth, height: displayHeight)

                case .after:
                    NativeImageView(
                        url: afterURL,
                        paused: task.previewPaused,
                        maxPixelDimension: viewerDimension,
                        hdrEnabled: afterFile.supportsHdr && store.preferences.hdrPreview,
                        dynamicRange: .high,
                        highPriority: true,
                        contentMode: .fit,
                        onLoadedSize: handleImageLoaded
                    )
                    .frame(width: displayWidth, height: displayHeight)

                case .compare:
                    ZStack {
                        // Right side: Optimized (full underneath)
                        NativeImageView(
                            url: afterURL,
                            paused: task.previewPaused,
                            maxPixelDimension: viewerDimension,
                            hdrEnabled: afterFile.supportsHdr && store.preferences.hdrPreview,
                            dynamicRange: .high,
                            highPriority: true,
                            contentMode: .fit,
                            onLoadedSize: handleImageLoaded
                        )
                        .frame(width: displayWidth, height: displayHeight)

                        // Left side: Original (vector clip avoids 8-bit SDR mask rasterization)
                        NativeImageView(
                            url: beforeURL,
                            paused: task.previewPaused,
                            maxPixelDimension: viewerDimension,
                            hdrEnabled: task.image.supportsHdr && store.preferences.hdrPreview,
                            dynamicRange: .high,
                            highPriority: true,
                            contentMode: .fit
                        )
                        .frame(width: displayWidth, height: displayHeight)
                        .clipShape(HorizontalSplitClip(ratio: splitRatio))

                        // Draggable divider line + Liquid Glass thumb (shown once image dimensions are ready)
                        if imagePixelSize.width > 0 {
                            compareDivider(width: displayWidth, height: displayHeight)
                        }
                    }
                    .coordinateSpace(name: "compareImageSpace")
                    .frame(width: displayWidth, height: displayHeight)
                }
            }
            if task.status == .processing || (failedSource != sourceKey && (imagePixelSize.width == 0 || waitingForSource)) {
                ProgressView()
                    .controlSize(.large)
                    .padding(18)
                    .glassEffect(.regular, in: .circle)
            }
        }
        .offset(offset)
    }

    private func compareDivider(width: CGFloat, height: CGFloat) -> some View {
        let xPos = width * splitRatio
        return ZStack {
            // Generous 36pt-wide vertical hit strip along the split line
            Color.white.opacity(0.001)
                .frame(width: 36, height: height)

            Rectangle()
                .fill(Color.white.opacity(0.92))
                .frame(width: 2, height: height)
                .shadow(color: .black.opacity(0.45), radius: 3)
                .allowsHitTesting(false)

            // Full-capsule draggable Liquid Glass handle
            HStack(spacing: 4) {
                Image(systemName: "chevron.left")
                Image(systemName: "chevron.right")
            }
            .font(.system(size: 11, weight: .bold))
            .foregroundStyle(.primary)
            .frame(width: 48, height: 32)
            .contentShape(Capsule())
            .glassEffect(.regular.interactive(), in: .capsule)
            .shadow(color: .black.opacity(0.28), radius: 8, y: 2)
        }
        .frame(width: 52, height: height)
        .contentShape(Rectangle())
        .position(x: xPos, y: height / 2)
        .onHover { hovering in
            if hovering, !isHoveringDivider {
                isHoveringDivider = true
                NSCursor.resizeLeftRight.push()
            } else if !hovering, isHoveringDivider {
                isHoveringDivider = false
                NSCursor.pop()
            }
        }
        .highPriorityGesture(
            DragGesture(minimumDistance: 0, coordinateSpace: .named("compareImageSpace"))
                .onChanged { value in
                    let clamped = min(max(value.location.x / max(width, 1), 0.0), 1.0)
                    splitRatio = clamped
                }
        )
    }

    // MARK: - Top Floating Liquid Glass Bar

    private var topBar: some View {
        GlassEffectContainer(spacing: 12) {
            HStack(spacing: 12) {
                // Resolution badge + HDR preview toggle
                HStack(spacing: 8) {
                    if imagePixelSize.width > 0 {
                        HStack(spacing: 6) {
                            Circle()
                                .fill(exportExt.accentColor)
                                .frame(width: 7, height: 7)
                            Text("\(Int(imagePixelSize.width)) × \(Int(imagePixelSize.height))")
                                .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        .fixedSize()
                        .padding(.horizontal, 12)
                        .padding(.vertical, 7)
                        .glassEffect(.regular, in: .capsule)
                        .glassEffectID("res-pill", in: dockGlassNS)
                    }

                    if task.supportsHdrPreview {
                        Button {
                            store.preferences.hdrPreview.toggle()
                        } label: {
                            Text("HDR")
                                .font(.system(size: 11, weight: .bold, design: .rounded))
                                .foregroundStyle(store.preferences.hdrPreview ? Color.orange : Color.secondary)
                                .lineLimit(1)
                                .fixedSize()
                                .padding(.horizontal, 10)
                                .padding(.vertical, 7)
                        }
                        .buttonStyle(.plain)
                        .glassEffect(.regular.interactive(), in: .capsule)
                        .glassEffectID("hdr-pill", in: dockGlassNS)
                        .help(l10n.hdrPreviewLabel)
                    }
                }

                Spacer()

                // Stage switcher pill (Original / Optimized / Compare)
                HStack(spacing: 4) {
                    stageButton(.before, title: l10n.original)
                    stageButton(.after, title: l10n.optimized)
                    stageButton(.compare, title: l10n.splitCompare)
                }
                .fixedSize()
                .padding(4)
                .glassEffect(.regular, in: .capsule)
                .glassEffectID("stage-pill", in: dockGlassNS)

                Spacer()

                // Animation toggle + Zoom controls
                HStack(spacing: 6) {
                    if task.displayImage.isAnimated {
                        Button {
                            store.togglePreviewPaused(for: task.id)
                        } label: {
                            Image(systemName: task.previewPaused ? "play.fill" : "pause.fill")
                                .font(.system(size: 11, weight: .semibold))
                                .frame(width: 28, height: 28)
                        }
                        .buttonStyle(.plain)
                        .glassEffect(.regular.interactive(), in: .circle)
                    }

                    HStack(spacing: 2) {
                        Button { adjustZoom(factor: 0.5) } label: {
                            Image(systemName: "minus")
                                .frame(width: 26, height: 26)
                        }
                        .buttonStyle(.plain)

                        Button { fitToViewport() } label: {
                            Text("\(Int((zoom * 100).rounded()))%")
                                .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                .lineLimit(1)
                                .fixedSize()
                                .frame(minWidth: 44)
                        }
                        .buttonStyle(.plain)
                        .help(l10n.fitToView)

                        Button { adjustZoom(factor: 2.0) } label: {
                            Image(systemName: "plus")
                                .frame(width: 26, height: 26)
                        }
                        .buttonStyle(.plain)

                        Divider().frame(height: 14).padding(.horizontal, 2)

                        Button { setActualSize() } label: {
                            Text(l10n.actualSize)
                                .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                .lineLimit(1)
                                .fixedSize()
                                .padding(.horizontal, 6)
                        }
                        .buttonStyle(.plain)
                    }
                    .fixedSize()
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
                    .glassEffect(.regular.interactive(), in: .capsule)
                }
            }
        }
    }

    private func stageButton(_ target: ViewerStage, title: String) -> some View {
        let selected = stage == target
        return Button {
            withAnimation(.spring(duration: 0.25)) {
                stage = target
            }
        } label: {
            Text(title)
                .font(.system(size: 12, weight: selected ? .semibold : .medium))
                .lineLimit(1)
                .fixedSize()
                .padding(.horizontal, 12)
                .padding(.vertical, 5)
                .background(selected ? Color.primary.opacity(0.14) : Color.clear, in: Capsule())
        }
        .buttonStyle(.plain)
    }

    // MARK: - Bottom Floating Liquid Glass Dock

    private var bottomDock: some View {
        GlassEffectContainer(spacing: 12) {
            HStack(spacing: 14) {
                // Backdrop swatch selector
                HStack(spacing: 6) {
                    ForEach(ViewerBackdrop.allCases) { item in
                        Button {
                            withAnimation(.easeInOut(duration: 0.2)) {
                                backdrop = item
                            }
                        } label: {
                            backdropSwatch(for: item)
                                .frame(width: 18, height: 18)
                                .clipShape(Circle())
                                .overlay {
                                    Circle()
                                        .strokeBorder(
                                            backdrop == item ? Color.accentColor : Color.white.opacity(0.45),
                                            lineWidth: backdrop == item ? 2 : 1
                                        )
                                }
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .glassEffect(.regular, in: .capsule)

                // Format + Quality/Colors live controls
                HStack(spacing: 12) {
                    Menu {
                        ForEach(SupportedExt.exportable) { ext in
                            Button(ext.displayName) {
                                let dropAnim = task.image.isAnimated && !ext.supportsAnimation
                                store.updateExportFormat(for: task.id, target: ext, firstFrameOnly: dropAnim)
                            }
                        }
                    } label: {
                        HStack(spacing: 5) {
                            Circle()
                                .fill(exportExt.accentColor)
                                .frame(width: 7, height: 7)
                            Text(exportExt.displayName)
                                .font(.system(size: 12, weight: .semibold, design: .rounded))
                            Image(systemName: "chevron.up.chevron.down")
                                .font(.system(size: 9))
                                .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(exportExt.accentColor.opacity(0.16), in: Capsule())
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()

                    HStack(spacing: 8) {
                        Text(isPalette ? l10n.colors : l10n.quality)
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(.secondary)

                        Slider(
                            value: $draftSliderValue,
                            in: isPalette ? 2...256 : 10...100,
                            onEditingChanged: { editing in
                                isDraggingSlider = editing
                                if !editing {
                                    commitSliderValue()
                                }
                            }
                        )
                        .frame(width: 140)

                        Text("\(Int(draftSliderValue.rounded()))")
                            .font(.system(size: 12, weight: .semibold, design: .monospaced))
                            .frame(width: 30, alignment: .trailing)
                    }

                    Divider().frame(height: 18)

                    // Size comparison readout
                    HStack(spacing: 6) {
                        Text(formatByteCount(task.image.size))
                            .foregroundStyle(.secondary)
                        Image(systemName: "arrow.right")
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                        if let optimized = task.optimized {
                            Text(formatByteCount(optimized.size))
                                .fontWeight(.semibold)
                            if let ratio = task.savingsRatio {
                                let pct = Int((ratio * 100).rounded())
                                Text(pct >= 0 ? "-\(pct)%" : "+\(abs(pct))%")
                                    .font(.system(size: 11, weight: .bold, design: .rounded))
                                    .foregroundStyle(pct >= 0 ? .green : .orange)
                                    .padding(.horizontal, 7)
                                    .padding(.vertical, 2)
                                    .background((pct >= 0 ? Color.green : Color.orange).opacity(0.16), in: Capsule())
                            }
                        } else {
                            ProgressView().controlSize(.mini)
                        }
                    }
                    .font(.system(size: 12, design: .rounded))
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .glassEffect(.regular, in: .capsule)
            }
        }
    }

    @ViewBuilder
    private func backdropSwatch(for item: ViewerBackdrop) -> some View {
        switch item {
        case .checkerboard:
            CheckerboardView(tileSize: 5)
        case .mesh:
            LinearGradient(colors: [.blue.opacity(0.6), .purple.opacity(0.6)], startPoint: .topLeading, endPoint: .bottomTrailing)
        case .dark:
            Color(red: 0.1, green: 0.1, blue: 0.12)
        case .light:
            Color.white
        case .slate:
            Color(red: 0.30, green: 0.34, blue: 0.40)
        case .ruby:
            Color(red: 0.72, green: 0.22, blue: 0.28)
        case .cobalt:
            Color(red: 0.18, green: 0.38, blue: 0.72)
        }
    }

    // MARK: - Gestures & Zoom Helpers

    private var panGesture: some Gesture {
        DragGesture()
            .onChanged { value in
                offset = CGSize(
                    width: dragStartOffset.width + value.translation.width,
                    height: dragStartOffset.height + value.translation.height
                )
            }
            .onEnded { _ in
                dragStartOffset = offset
            }
    }

    private var pinchGesture: some Gesture {
        MagnifyGesture()
            .onChanged { value in
                zoom = clampZoom(baseMagnification * value.magnification)
            }
            .onEnded { _ in
                baseMagnification = zoom
            }
    }

    private func handleImageLoaded(_ size: CGSize) {
        imagePixelSize = size
        if !hasAutoFitted {
            fitToViewport()
        }
    }

    private func fitToViewport() {
        guard imagePixelSize.width > 0, imagePixelSize.height > 0,
              viewportSize.width > 120, viewportSize.height > 180
        else { return }
        hasAutoFitted = true
        let usableW = viewportSize.width - 100
        let usableH = viewportSize.height - 170
        let ratio = min(usableW / imagePixelSize.width, usableH / imagePixelSize.height, 1.0)
        withAnimation(.spring(duration: 0.28)) {
            zoom = clampZoom(ratio)
            baseMagnification = zoom
            offset = .zero
            dragStartOffset = .zero
        }
    }

    private func setActualSize() {
        withAnimation(.spring(duration: 0.25)) {
            zoom = 1.0
            baseMagnification = 1.0
            offset = .zero
            dragStartOffset = .zero
        }
    }

    private func adjustZoom(factor: CGFloat) {
        withAnimation(.spring(duration: 0.2)) {
            zoom = clampZoom(zoom * factor)
            baseMagnification = zoom
        }
    }

    private func clampZoom(_ value: CGFloat) -> CGFloat {
        min(max(value, minZoom), maxZoom)
    }

    private func commitSliderValue() {
        let value = Int(draftSliderValue.rounded())
        store.updateOptions(for: task.id) { opts in
            if isPalette {
                opts.color = value
            } else {
                opts.quality = value
            }
        }
    }

    private func installScrollWheelMonitor() {
        scrollMonitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            let delta = event.scrollingDeltaY
            if abs(delta) > 0.01 {
                let factor: CGFloat = delta > 0 ? 1.08 : (1.0 / 1.08)
                zoom = clampZoom(zoom * factor)
                baseMagnification = zoom
            }
            return nil
        }
    }
}

private struct HorizontalSplitClip: Shape {
    let ratio: CGFloat

    func path(in rect: CGRect) -> Path {
        Path(CGRect(x: rect.minX, y: rect.minY, width: rect.width * ratio, height: rect.height))
    }
}
