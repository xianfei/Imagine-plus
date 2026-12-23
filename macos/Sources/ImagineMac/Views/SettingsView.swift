import SwiftUI

struct SettingsView: View {
    @Environment(AppStore.self) private var store

    private var l10n: L10n { store.l10n }

    var body: some View {
        TabView {
            GeneralSettingsTab()
                .tabItem {
                    Label(l10n.generalTab, systemImage: "gearshape")
                }

            CompressionSettingsTab()
                .tabItem {
                    Label(l10n.formatsTab, systemImage: "slider.horizontal.3")
                }
        }
        .frame(width: 650, height: 530)
    }
}

// MARK: - General Settings

private struct GeneralSettingsTab: View {
    @Environment(AppStore.self) private var store

    private var l10n: L10n { store.l10n }
    private var maxCores: Int { max(ProcessInfo.processInfo.activeProcessorCount, 2) }

    var body: some View {
        @Bindable var store = store

        Form {
            Section {
                Picker(l10n.languageLabel, selection: $store.preferences.language) {
                    ForEach(AppLanguage.allCases) { lang in
                        Text(lang.label).tag(lang)
                    }
                }

                Picker(l10n.closeBehaviorLabel, selection: $store.preferences.closeBehavior) {
                    Text(l10n.closeBehaviorQuit).tag(CloseButtonBehavior.quitApp)
                    Text(l10n.closeBehaviorWindow).tag(CloseButtonBehavior.closeWindow)
                }

                Picker(l10n.concurrencyLabel, selection: $store.preferences.concurrency) {
                    Text("\(l10n.autoLabel) (\(max(maxCores - 1, 1)))").tag(0)
                    ForEach(1...maxCores, id: \.self) { count in
                        Text("\(count)").tag(count)
                    }
                }
            }

            Section {
                Toggle(l10n.keepMetadataLabel, isOn: $store.preferences.keepMetadata)
                    .onChange(of: store.preferences.keepMetadata) { _, _ in
                        store.reoptimizeAllForGlobalSettings()
                    }

                Toggle(l10n.progressiveLabel, isOn: $store.preferences.progressive)
                    .onChange(of: store.preferences.progressive) { _, _ in
                        store.reoptimizeAllForGlobalSettings()
                    }

                Toggle(l10n.keep10bitLabel, isOn: $store.preferences.keep10bit)
                    .onChange(of: store.preferences.keep10bit) { _, _ in
                        store.reoptimizeAllForGlobalSettings()
                    }

                Picker(l10n.hdrMappingLabel, selection: $store.preferences.vividHdr) {
                    Text(l10n.hdrNatural).tag(false)
                    Text(l10n.hdrVivid).tag(true)
                }
                .onChange(of: store.preferences.vividHdr) { _, _ in
                    store.reoptimizeSDRExports()
                }

                Toggle(l10n.hdrPreviewLabel, isOn: $store.preferences.hdrPreview)

                Toggle(l10n.showSummaryLabel, isOn: $store.preferences.showOutputTotal)

                Toggle(l10n.checkUpdatesOnLaunch, isOn: $store.preferences.checkUpdates)
            }

            Section {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text("Imagine+ macOS")
                            .fontWeight(.medium)
                        HStack(spacing: 8) {
                            Text("v\(UpdateInfo.currentAppVersion)")
                                .font(.caption.monospaced())
                                .foregroundStyle(.secondary)

                            switch store.updateCheckStatus {
                            case .idle:
                                EmptyView()
                            case .checking:
                                EmptyView()
                            case .upToDate:
                                Label(l10n.upToDateToast, systemImage: "checkmark.circle.fill")
                                    .font(.caption)
                                    .foregroundStyle(.green)
                            case .failed(let msg):
                                Label(msg, systemImage: "exclamationmark.circle.fill")
                                    .font(.caption)
                                    .foregroundStyle(.orange)
                            }
                        }
                    }

                    Spacer()

                    Button {
                        Task {
                            await store.checkForUpdates(source: .settings)
                        }
                    } label: {
                        if store.isCheckingForUpdates {
                            HStack(spacing: 6) {
                                ProgressView().controlSize(.mini)
                                Text(l10n.checkingUpdates)
                            }
                        } else {
                            Text(l10n.checkForUpdatesNow)
                        }
                    }
                    .disabled(store.isCheckingForUpdates)
                }
            }
        }
        .formStyle(.grouped)
    }
}

// MARK: - Compression Settings (Format Mapping + Standard / Matrix Output Options)

private struct CompressionSettingsTab: View {
    @Environment(AppStore.self) private var store

    private var l10n: L10n { store.l10n }

    private let mappingColumns = [
        GridItem(.flexible(), spacing: 16),
        GridItem(.flexible(), spacing: 16),
    ]

    var body: some View {
        @Bindable var store = store

        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    // Section 1: Input -> Output Format Mapping
                    GroupBox {
                        VStack(alignment: .leading, spacing: 10) {
                            Text(l10n.formatMappingDesc)
                                .font(.caption)
                                .foregroundStyle(.secondary)

                            LazyVGrid(columns: mappingColumns, spacing: 10) {
                                ForEach(SupportedExt.allCases) { source in
                                    FormatMappingRow(sourceExt: source)
                                }
                            }
                        }
                        .padding(6)
                    } label: {
                        Text(l10n.formatMappingTitle)
                            .font(.headline)
                    }

                    // Section 2: Output Parameters (Standard per-format sliders OR Input×Output Matrix)
                    GroupBox {
                        VStack(alignment: .leading, spacing: 12) {
                            HStack {
                                Toggle(l10n.qualityMatrixToggle, isOn: $store.preferences.matrixEnabled)
                                    .toggleStyle(.switch)
                                    .controlSize(.small)

                                Spacer()

                                if store.preferences.matrixEnabled && !store.preferences.qualityMatrix.isEmpty {
                                    Button(l10n.clearMatrix) {
                                        store.preferences.qualityMatrix.removeAll()
                                    }
                                    .controlSize(.small)
                                }
                            }

                            Divider()

                            if store.preferences.matrixEnabled {
                                QualityMatrixGrid()
                            } else {
                                VStack(spacing: 10) {
                                    ForEach(SupportedExt.exportable) { ext in
                                        OutputQualityRow(targetExt: ext)
                                    }
                                }
                            }
                        }
                        .padding(6)
                    } label: {
                        Text(l10n.outputParamsTitle)
                            .font(.headline)
                    }
                    // Section 3: PDF Rasterization Options
                    GroupBox {
                        VStack(alignment: .leading, spacing: 10) {
                            Text(l10n.pdfSettingsDesc)
                                .font(.caption)
                                .foregroundStyle(.secondary)

                            HStack(spacing: 12) {
                                Text(l10n.pdfDpiLabel)
                                    .font(.system(size: 12.5))

                                Spacer()

                                Picker("", selection: Binding(
                                    get: { [72, 150, 300].contains(store.preferences.pdfDpi) ? store.preferences.pdfDpi : 0 },
                                    set: { val in
                                        if val > 0 {
                                            store.preferences.pdfDpi = val
                                        } else if [72, 150, 300].contains(store.preferences.pdfDpi) {
                                            store.preferences.pdfDpi = 200
                                        }
                                    }
                                )) {
                                    Text("72 PPI").tag(72)
                                    Text("150 PPI").tag(150)
                                    Text("300 PPI").tag(300)
                                    Text(l10n.pdfDpiCustom).tag(0)
                                }
                                .labelsHidden()
                                .controlSize(.small)
                                .frame(width: 110)

                                TextField("150", value: $store.preferences.pdfDpi, format: .number)
                                    .textFieldStyle(.roundedBorder)
                                    .controlSize(.small)
                                    .multilineTextAlignment(.trailing)
                                    .frame(width: 62)
                                    .onChange(of: store.preferences.pdfDpi) { _, newVal in
                                        let clamped = min(max(newVal, 36), 600)
                                        if clamped != newVal {
                                            store.preferences.pdfDpi = clamped
                                        }
                                    }

                                Text("PPI")
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(.secondary)
                            }

                            Toggle(l10n.pdfWhiteBgLabel, isOn: $store.preferences.pdfWhiteBg)
                                .toggleStyle(.switch)
                                .controlSize(.small)
                        }
                        .padding(6)
                    } label: {
                        Text(l10n.pdfSettingsTitle)
                            .font(.headline)
                    }
                }
                .padding(16)
            }

            Divider()

            HStack {
                Button(l10n.restoreFactory) {
                    store.preferences.defaultOptions = AppPreferences.factoryDefaultOptions()
                    store.preferences.qualityMatrix.removeAll()
                    store.preferences.matrixEnabled = false
                    store.preferences.pdfDpi = 150
                    store.preferences.pdfWhiteBg = true
                }

                Spacer()

                Button(l10n.applyDefaultsToAll) {
                    store.applyDefaultsToAllTasks()
                }
                .buttonStyle(.glassProminent)
                .disabled(store.tasks.isEmpty)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
    }
}

private struct FormatMappingRow: View {
    let sourceExt: SupportedExt
    @Environment(AppStore.self) private var store

    private var targetExt: SupportedExt {
        let fallback: SupportedExt = (sourceExt == .bmp || sourceExt == .raw) ? .jpg : (sourceExt == .pdf ? .png : sourceExt)
        let configured = store.preferences.defaults(for: sourceExt).exportExt ?? fallback
        if configured == .bmp || configured == .raw { return .jpg }
        if configured == .pdf { return .png }
        return configured
    }

    var body: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(sourceExt.accentColor)
                .frame(width: 7, height: 7)

            Text(sourceExt.displayName)
                .font(.system(size: 12.5, weight: .semibold, design: .rounded))
                .frame(width: 44, alignment: .leading)

            Image(systemName: "arrow.right")
                .font(.system(size: 10, weight: .medium))
                .foregroundStyle(.tertiary)

            Spacer()

            Picker("", selection: Binding(
                get: { targetExt },
                set: { newTarget in
                    var updated = store.preferences.defaults(for: sourceExt)
                    updated.exportExt = newTarget
                    store.preferences.setDefaults(updated, for: sourceExt)
                }
            )) {
                ForEach(SupportedExt.exportable) { ext in
                    Text(ext.displayName).tag(ext)
                }
            }
            .labelsHidden()
            .controlSize(.small)
            .frame(width: 92)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .background(Color.primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

private struct OutputQualityRow: View {
    let targetExt: SupportedExt
    @Environment(AppStore.self) private var store

    private var current: OptimizeOptions {
        store.preferences.defaults(for: targetExt)
    }

    private var isPalette: Bool {
        targetExt.usesPalette
    }

    private var metricValue: Binding<Double> {
        Binding(
            get: {
                if isPalette {
                    return Double(current.color ?? 128)
                } else {
                    return Double(current.quality ?? (targetExt == .avif ? 50 : 80))
                }
            },
            set: { newVal in
                var updated = current
                if isPalette {
                    updated.color = Int(newVal.rounded())
                } else {
                    updated.quality = Int(newVal.rounded())
                }
                store.preferences.setDefaults(updated, for: targetExt)
            }
        )
    }

    var body: some View {
        HStack(spacing: 12) {
            HStack(spacing: 6) {
                Circle()
                    .fill(targetExt.accentColor)
                    .frame(width: 8, height: 8)
                Text(targetExt.displayName)
                    .font(.system(size: 12.5, weight: .semibold, design: .rounded))
                    .frame(width: 46, alignment: .leading)
            }

            Slider(
                value: metricValue,
                in: isPalette ? 2...256 : 10...100
            )
            .controlSize(.small)

            Text(isPalette ? "\(Int(metricValue.wrappedValue)) \(store.l10n.colors)" : "\(Int(metricValue.wrappedValue))%")
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(.secondary)
                .frame(width: 66, alignment: .trailing)
        }
    }
}

private struct QualityMatrixGrid: View {
    @Environment(AppStore.self) private var store

    private var l10n: L10n { store.l10n }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(l10n.qualityMatrixHint)
                .font(.caption)
                .foregroundStyle(.secondary)

            Grid(alignment: .center, horizontalSpacing: 6, verticalSpacing: 6) {
                // Header row
                GridRow {
                    Text(l10n.inputFormatCol)
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: 62, alignment: .leading)

                    ForEach(SupportedExt.exportable) { target in
                        VStack(spacing: 1) {
                            Text(target.displayName)
                                .font(.system(size: 11, weight: .semibold, design: .rounded))
                            Text(target.usesPalette ? l10n.colors : "%")
                                .font(.system(size: 9.5))
                                .foregroundStyle(.tertiary)
                        }
                        .frame(maxWidth: .infinity)
                    }
                }
                .padding(.bottom, 2)

                Divider()
                    .gridCellUnsizedAxes(.horizontal)

                // Source format rows
                ForEach(SupportedExt.allCases) { source in
                    GridRow {
                        HStack(spacing: 5) {
                            Circle()
                                .fill(source.accentColor)
                                .frame(width: 6, height: 6)
                            Text(source.displayName)
                                .font(.system(size: 11.5, weight: .semibold, design: .rounded))
                        }
                        .frame(width: 62, alignment: .leading)

                        ForEach(SupportedExt.exportable) { target in
                            MatrixCellField(source: source, target: target)
                        }
                    }
                }
            }
        }
    }
}

private struct MatrixCellField: View {
    let source: SupportedExt
    let target: SupportedExt
    @Environment(AppStore.self) private var store

    @State private var text: String = ""
    @FocusState private var isFocused: Bool

    private var range: ClosedRange<Int> {
        target.usesPalette ? 2...256 : 10...100
    }

    private var fallbackValue: Int {
        let def = store.preferences.defaults(for: target)
        return target.usesPalette
            ? (def.color ?? 128)
            : (def.quality ?? (target == .avif ? 50 : 80))
    }

    private var storedValue: Int? {
        store.preferences.matrixValue(source: source, target: target)
    }

    var body: some View {
        TextField("\(fallbackValue)", text: $text)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
            .multilineTextAlignment(.center)
            .font(.system(size: 11.5, design: .monospaced))
            .focused($isFocused)
            .frame(maxWidth: .infinity)
            .onAppear {
                text = storedValue.map(String.init) ?? ""
            }
            .onChange(of: storedValue) { _, newVal in
                if !isFocused {
                    text = newVal.map(String.init) ?? ""
                }
            }
            .onChange(of: isFocused) { _, focused in
                if !focused {
                    commitText()
                }
            }
            .onSubmit {
                commitText()
            }
    }

    private func commitText() {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            store.preferences.setMatrixValue(nil, source: source, target: target)
            text = ""
            return
        }
        if let parsed = Int(trimmed) {
            let clamped = min(max(parsed, range.lowerBound), range.upperBound)
            store.preferences.setMatrixValue(clamped, source: source, target: target)
            text = String(clamped)
        } else {
            text = storedValue.map(String.init) ?? ""
        }
    }
}
