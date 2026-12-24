import SwiftUI

struct SettingsView: View {
    @Environment(AppStore.self) private var store

    private var l10n: L10n { store.l10n }

    var body: some View {
        TabView {
            Tab(l10n.generalTab, systemImage: "gearshape") {
                GeneralSettingsTab()
                    .frame(height: 320)
            }
            Tab(l10n.formatsTab, systemImage: "arrow.triangle.2.circlepath") {
                FormatSettingsTab()
                    .frame(height: 350)
            }
            Tab(l10n.outputParamsTitle, systemImage: "slider.horizontal.3") {
                OutputSettingsTab()
                    .frame(height: store.preferences.matrixEnabled ? 550 : 450)
            }
            Tab("HDR", systemImage: "sun.max") {
                HDRSettingsTab()
                    .frame(height: 334)
            }
            Tab("PDF", systemImage: "doc.richtext") {
                PDFSettingsTab()
                    .frame(height: 294)
            }
        }
        .frame(width: 650)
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
                        Text(lang.label(in: l10n)).tag(lang)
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

private struct FormatSettingsTab: View {
    @Environment(AppStore.self) private var store
    private var l10n: L10n { store.l10n }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                Section {
                    Text(l10n.formatMappingDesc)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    LazyVGrid(columns: [GridItem(.flexible(), spacing: 16), GridItem(.flexible())], spacing: 10) {
                        ForEach(SupportedExt.allCases) { source in
                            FormatMappingRow(sourceExt: source)
                        }
                    }
                    .padding(.vertical, 4)
                }
            }
            .formStyle(.grouped)

            DefaultsBar {
                for ext in SupportedExt.allCases {
                    var options = store.preferences.defaults(for: ext)
                    options.exportExt = OptimizeOptions.factoryDefault(for: ext).exportExt
                    store.preferences.setDefaults(options, for: ext)
                }
            }
        }
    }
}

private struct OutputSettingsTab: View {
    @Environment(AppStore.self) private var store
    private var l10n: L10n { store.l10n }

    var body: some View {
        @Bindable var store = store
        VStack(spacing: 0) {
            Form {
                Section {
                    Toggle(l10n.qualityMatrixToggle, isOn: $store.preferences.matrixEnabled)

                    if store.preferences.matrixEnabled {
                        QualityMatrixGrid()
                        if !store.preferences.qualityMatrix.isEmpty {
                            Button(l10n.clearMatrix) { store.preferences.qualityMatrix.removeAll() }
                        }
                    } else {
                        ForEach(SupportedExt.exportable) { ext in
                            OutputQualityRow(targetExt: ext)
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
                }
            }
            .formStyle(.grouped)

            DefaultsBar {
                for ext in SupportedExt.exportable {
                    let defaults = OptimizeOptions.factoryDefault(for: ext)
                    var options = store.preferences.defaults(for: ext)
                    options.color = defaults.color
                    options.quality = defaults.quality
                    store.preferences.setDefaults(options, for: ext)
                }
                store.preferences.qualityMatrix.removeAll()
                store.preferences.matrixEnabled = false
                store.preferences.keepMetadata = true
                store.preferences.progressive = true
            }
        }
    }
}

private struct HDRSettingsTab: View {
    @Environment(AppStore.self) private var store
    private var l10n: L10n { store.l10n }

    var body: some View {
        @Bindable var store = store
        Form {
            Section {
                HDRMappingPicker(vivid: $store.preferences.vividHdr, l10n: l10n)
                    .onChange(of: store.preferences.vividHdr) { _, _ in
                        store.reoptimizeSDRExports()
                    }
            }

            Section {
                Toggle(l10n.hdrPreviewLabel, isOn: $store.preferences.hdrPreview)
                Toggle(l10n.keep10bitLabel, isOn: $store.preferences.keep10bit)
                    .onChange(of: store.preferences.keep10bit) { _, _ in
                        store.reoptimizeAllForGlobalSettings()
                    }
            }
        }
        .formStyle(.grouped)
    }
}

private struct PDFSettingsTab: View {
    @Environment(AppStore.self) private var store
    private var l10n: L10n { store.l10n }
    private let presets = [72, 150, 300]
    @State private var draft: String?
    @FocusState private var editing: Bool

    // Accept partial input without losing a valid edit when the user switches tabs.
    private var resolution: Binding<String> {
        Binding(
            get: { draft ?? String(store.preferences.pdfDpi) },
            set: { text in
                draft = text
                if let value = Int(text), (36...600).contains(value) {
                    store.preferences.pdfDpi = value
                }
            }
        )
    }

    var body: some View {
        @Bindable var store = store
        let dpi = store.preferences.pdfDpi
        VStack(spacing: 0) {
            Form {
                Section {
                    Picker(l10n.pdfDpiLabel, selection: Binding(
                        get: { presets.contains(dpi) ? dpi : 0 },
                        set: { value in
                            draft = nil
                            if value == 0 {
                                if presets.contains(dpi) { store.preferences.pdfDpi = 200 }
                                editing = true
                            } else {
                                store.preferences.pdfDpi = value
                            }
                        }
                    )) {
                        ForEach(presets, id: \.self) { Text("\($0) PPI").tag($0) }
                        Text(l10n.pdfDpiCustom).tag(0)
                    }
                    .pickerStyle(.segmented)
                    LabeledContent(l10n.pdfRange) {
                        TextField(l10n.pdfDpiLabel, text: resolution)
                            .labelsHidden()
                            .textFieldStyle(.roundedBorder)
                            .multilineTextAlignment(.trailing)
                            .frame(width: 70)
                            .focused($editing)
                            .onChange(of: editing) { _, focused in
                                if !focused { draft = nil }
                            }
                            .onSubmit { draft = nil }
                            .onDisappear { draft = nil }
                        Text("PPI").foregroundStyle(.secondary)
                    }
                } header: {
                    Text(l10n.pdfSettingsTitle)
                } footer: {
                    Text(l10n.pdfSettingsDesc)
                }
                Section {
                    Toggle(l10n.pdfWhiteBgLabel, isOn: $store.preferences.pdfWhiteBg)
                }
            }
            .formStyle(.grouped)

            DefaultsBar {
                draft = nil
                store.preferences.pdfDpi = 150
                store.preferences.pdfWhiteBg = true
            }
        }
    }
}

private struct DefaultsBar: View {
    @Environment(AppStore.self) private var store
    let reset: () -> Void

    var body: some View {
        Divider()
        HStack {
            Button(store.l10n.restoreFactory, action: reset)
            Spacer()
            Button(store.l10n.applyDefaultsToAll) {
                store.applyDefaultsToAllTasks()
            }
            .buttonStyle(.glassProminent)
            .disabled(store.tasks.isEmpty)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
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

            Image(systemName: "arrow.forward")
                .font(.system(size: 10, weight: .medium))
                .foregroundStyle(.tertiary)

            Spacer()

            Picker(sourceExt.displayName, selection: Binding(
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
                    return Double(current.quality ?? targetExt.defaultQuality)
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
                .frame(width: 104, alignment: .trailing)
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
            : (def.quality ?? target.defaultQuality)
    }

    private var storedValue: Int? {
        store.preferences.matrixValue(source: source, target: target)
    }

    var body: some View {
        TextField("\(source.displayName) → \(target.displayName)", text: $text, prompt: Text("\(fallbackValue)"))
            .labelsHidden()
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
