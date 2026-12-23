import SwiftUI

struct TaskCardView: View {
    let task: TaskItem
    @Environment(AppStore.self) private var store
    @Environment(\.colorScheme) private var colorScheme

    @State private var pdfThumbnail: URL?
    @State private var isHovered: Bool = false
    @State private var draftSliderValue: Double = 80
    @State private var isDraggingSlider: Bool = false

    private var l10n: L10n { store.l10n }
    private var exportExt: SupportedExt { task.exportExt }
    private var isPalette: Bool { exportExt.usesPalette }

    private var cardSurfaceColor: Color {
        colorScheme == .dark
            ? Color(red: 0.14, green: 0.15, blue: 0.19)
            : Color.white.opacity(0.94)
    }

    private var badgeSurfaceColor: Color {
        colorScheme == .dark
            ? Color(red: 0.12, green: 0.13, blue: 0.16).opacity(0.9)
            : Color.white.opacity(0.92)
    }

    private var currentMetricValue: Double {
        if isPalette {
            return Double(task.options.color ?? 128)
        } else {
            return Double(task.options.quality ?? (exportExt == .avif ? 50 : 80))
        }
    }

    private var sliderRange: ClosedRange<Double> {
        isPalette ? 2...256 : 10...100
    }

    var body: some View {
        VStack(spacing: 0) {
            previewArea
            Divider().opacity(0.22)
            controlsArea
        }
        .background(cardSurfaceColor)
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .strokeBorder(
                    colorScheme == .dark
                        ? Color.white.opacity(isHovered ? 0.24 : 0.10)
                        : Color.black.opacity(isHovered ? 0.14 : 0.07),
                    lineWidth: 1
                )
        }
        .shadow(color: .black.opacity(isHovered ? 0.12 : 0.05), radius: isHovered ? 12 : 6, y: isHovered ? 6 : 2)
        .animation(.easeOut(duration: 0.16), value: isHovered)
        .onHover { hovering in
            isHovered = hovering
        }
        .onAppear {
            draftSliderValue = currentMetricValue
        }
        .onChange(of: task.options) { _, _ in
            if !isDraggingSlider {
                draftSliderValue = currentMetricValue
            }
        }
        .contextMenu {
            Button {
                if task.status != .fail {
                    store.activeCompareTaskID = task.id
                }
            } label: {
                Label(l10n.inspect, systemImage: "slider.horizontal.below.square.and.square.filled")
            }
            .disabled(task.status == .fail)

            Divider()

            Button {
                store.saveTasks([task], type: .over)
            } label: {
                Label(l10n.saveOverwrite, systemImage: "square.and.arrow.down")
            }
            .disabled(!task.isSavable)

            Button {
                store.saveTasks([task], type: .saveAs)
            } label: {
                Label(l10n.saveAs, systemImage: "square.and.arrow.down.on.square")
            }
            .disabled(!task.isSavable)

            Button {
                store.revealInFinder(task: task)
            } label: {
                Label(l10n.revealOriginal, systemImage: "folder")
            }

            Divider()

            if task.status == .fail {
                Button {
                    store.retryTask(id: task.id)
                } label: {
                    Label(l10n.retry, systemImage: "arrow.clockwise")
                }
            }

            Button(role: .destructive) {
                store.removeTask(id: task.id)
            } label: {
                Label(l10n.remove, systemImage: "trash")
            }
        }
    }

    // MARK: - Thumbnail Preview

    private var previewArea: some View {
        ZStack {
            CheckerboardView(
                tileSize: 9,
                lightColor: colorScheme == .dark ? NSColor(white: 0.20, alpha: 1.0) : NSColor(white: 0.96, alpha: 1.0),
                darkColor: colorScheme == .dark ? NSColor(white: 0.16, alpha: 1.0) : NSColor(white: 0.91, alpha: 1.0)
            )

            let displayFile = task.displayImage
            let previewURL: URL = {
                if task.previewPaused, let poster = displayFile.posterFileURL {
                    return poster
                }
                return displayFile.displayFileURL
            }()

            ZStack {
                if let url = displayFile.ext == .pdf ? pdfThumbnail : previewURL {
                    NativeImageView(
                        url: url,
                        paused: task.previewPaused,
                        maxPixelDimension: 640,
                        hdrEnabled: displayFile.supportsHdr && store.preferences.hdrPreview,
                        dynamicRange: .constrainedHigh,
                        contentMode: .fit
                    )
                    .id(displayFile.id)
                }
            }
            .task(id: displayFile.ext == .pdf ? task.revision : nil) {
                guard displayFile.ext == .pdf else { return }
                pdfThumbnail = nil
                try? await Task.sleep(for: .milliseconds(75))
                guard !Task.isCancelled else { return }
                let url = try? await RustBridge.sourcePreview(image: displayFile, options: task.options, thumbnail: true)
                if !Task.isCancelled { pdfThumbnail = url }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .opacity(task.status == .processing ? 0.55 : 1.0)

            if task.status == .processing {
                ProgressView()
                    .controlSize(.regular)
                    .padding(10)
                    .background(badgeSurfaceColor, in: Circle())
            }

            // Lightweight crisp corner pills (avoiding per-card backdrop blur layers for 120fps scroll)
            VStack {
                HStack(alignment: .top, spacing: 6) {
                    statusPill
                    Spacer()
                    if isHovered || task.status == .fail {
                        hoverActions
                    }
                }
                Spacer()
                HStack(spacing: 6) {
                    if task.displayImage.isAnimated {
                        animationPill
                    }
                    if task.options.resize?.enabled == true {
                        Text(l10n.resizedTag)
                            .font(.system(size: 10, weight: .semibold, design: .rounded))
                            .foregroundStyle(.white)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(Color.blue.opacity(0.85), in: Capsule())
                    }
                    Spacer()
                }
            }
            .padding(10)
        }
        .frame(height: 164)
        .clipped()
        .contentShape(Rectangle())
        .onTapGesture {
            if task.status != .fail {
                store.activeCompareTaskID = task.id
            }
        }
    }

    @ViewBuilder
    private var statusPill: some View {
        switch task.status {
        case .pending:
            Image(systemName: "clock")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(badgeSurfaceColor, in: Capsule())

        case .processing:
            ProgressView().controlSize(.mini)
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(badgeSurfaceColor, in: Capsule())

        case .done:
            if task.saved {
                Label(l10n.savedLabel, systemImage: "checkmark.circle.fill")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(.green)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(badgeSurfaceColor, in: Capsule())
            } else if let ratio = task.savingsRatio {
                let pct = Int((ratio * 100).rounded())
                let isSmaller = pct > 0
                Text(isSmaller ? "-\(pct)%" : "+\(abs(pct))%")
                    .font(.system(size: 11, weight: .bold, design: .rounded))
                    .foregroundStyle(isSmaller ? Color.green : Color.orange)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(badgeSurfaceColor, in: Capsule())
                    .shadow(color: .black.opacity(0.08), radius: 2, y: 1)
            }

        case .fail:
            Button {
                store.retryTask(id: task.id)
            } label: {
                Label(l10n.retry, systemImage: "exclamationmark.triangle.fill")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(.red)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(badgeSurfaceColor, in: Capsule())
            }
            .buttonStyle(.plain)
            .help(task.errorMessage ?? "Optimization failed")
        }
    }

    private var animationPill: some View {
        Button {
            store.togglePreviewPaused(for: task.id)
        } label: {
            HStack(spacing: 4) {
                Image(systemName: task.previewPaused ? "play.fill" : "pause.fill")
                    .font(.system(size: 9, weight: .bold))
                Text(l10n.animated)
                    .font(.system(size: 10, weight: .semibold, design: .rounded))
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(badgeSurfaceColor, in: Capsule())
        }
        .buttonStyle(.plain)
    }

    private var hoverActions: some View {
        HStack(spacing: 6) {
            if task.isSavable {
                Menu {
                    Button(l10n.saveOverwrite) {
                        store.saveTasks([task], type: .over)
                    }
                    Button(l10n.saveAs) {
                        store.saveTasks([task], type: .saveAs)
                    }
                } label: {
                    Image(systemName: "arrow.down.to.line")
                        .font(.system(size: 11, weight: .semibold))
                        .frame(width: 26, height: 26)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .frame(width: 26, height: 26)
                .background(badgeSurfaceColor, in: Circle())
                .shadow(color: .black.opacity(0.10), radius: 3, y: 1)
            }

            Button {
                store.removeTask(id: task.id)
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .bold))
                    .frame(width: 26, height: 26)
                    .background(badgeSurfaceColor, in: Circle())
                    .shadow(color: .black.opacity(0.10), radius: 3, y: 1)
            }
            .buttonStyle(.plain)
        }
    }

    // MARK: - Controls & Metadata

    private var controlsArea: some View {
        VStack(alignment: .leading, spacing: 10) {
            // File name + byte sizes
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(task.image.fileName)
                    .font(.system(size: 12, weight: .semibold))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(task.image.originalName)

                Spacer(minLength: 4)

                sizeSummary
            }

            // Format selector + Quality/Color slider
            HStack(spacing: 8) {
                formatMenu

                HStack(spacing: 6) {
                    Slider(
                        value: $draftSliderValue,
                        in: sliderRange,
                        onEditingChanged: { editing in
                            isDraggingSlider = editing
                            if !editing {
                                commitSliderValue()
                            }
                        }
                    )
                    .controlSize(.mini)

                    Text("\(Int(draftSliderValue.rounded()))")
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .frame(width: 26, alignment: .trailing)
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 11)
    }

    private var sizeSummary: some View {
        HStack(spacing: 4) {
            Text(formatByteCount(task.image.size))
                .foregroundStyle(.secondary)
            if let optimized = task.optimized {
                Image(systemName: "arrow.right")
                    .font(.system(size: 8, weight: .semibold))
                    .foregroundStyle(.tertiary)
                Text(formatByteCount(optimized.size))
                    .foregroundStyle(task.isSizeIncreased ? .orange : .primary)
                    .fontWeight(.semibold)
            }
        }
        .font(.system(size: 10.5, design: .rounded))
        .lineLimit(1)
    }

    private var formatMenu: some View {
        Menu {
            ForEach(SupportedExt.exportable) { ext in
                Button {
                    let dropAnim = task.image.isAnimated && !ext.supportsAnimation
                    store.updateExportFormat(for: task.id, target: ext, firstFrameOnly: dropAnim)
                } label: {
                    HStack {
                        Text(ext.displayName)
                        if ext == exportExt {
                            Image(systemName: "checkmark")
                        }
                    }
                }
            }

            if task.image.isAnimated && exportExt.supportsAnimation {
                Divider()
                let isFirstOnly = task.options.firstFrameOnly == true
                Button {
                    store.updateExportFormat(for: task.id, target: exportExt, firstFrameOnly: !isFirstOnly)
                } label: {
                    Label(
                        isFirstOnly ? l10n.keepAnimation : l10n.firstFrameOnly,
                        systemImage: isFirstOnly ? "play.rectangle" : "photo"
                    )
                }
            }
        } label: {
            HStack(spacing: 4) {
                Circle()
                    .fill(exportExt.accentColor)
                    .frame(width: 6, height: 6)
                Text(exportExt.displayName)
                    .font(.system(size: 10.5, weight: .semibold, design: .rounded))
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(exportExt.accentColor.opacity(0.14), in: Capsule())
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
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
}
