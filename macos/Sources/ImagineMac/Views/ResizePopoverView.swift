import SwiftUI

struct ResizePopoverView: View {
    @Environment(AppStore.self) private var store
    @Binding var isPresented: Bool

    @State private var mode: ResizeMode = .longEdge
    @State private var values: [ResizeMode: Int] = [
        .longEdge: 1920,
        .shortEdge: 1080,
        .scale: 50,
    ]

    private var l10n: L10n { store.l10n }

    private var currentValue: Int {
        values[mode] ?? mode.defaultValue
    }

    private var valueBinding: Binding<Double> {
        Binding(
            get: { Double(currentValue) },
            set: { newVal in
                let snapped = (newVal / Double(mode.step)).rounded() * Double(mode.step)
                let clamped = min(max(Int(snapped), mode.range.lowerBound), mode.range.upperBound)
                values[mode] = clamped
            }
        )
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label(l10n.resize, systemImage: "arrow.up.left.and.arrow.down.right")
                    .font(.headline)
                Spacer()
                if store.resizeOptions.enabled {
                    Text(l10n.resizedTag)
                        .font(.system(size: 10, weight: .semibold, design: .rounded))
                        .foregroundStyle(.blue)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(Color.blue.opacity(0.14), in: Capsule())
                }
            }

            Picker("", selection: $mode) {
                Text(l10n.resizeLongEdge).tag(ResizeMode.longEdge)
                Text(l10n.resizeShortEdge).tag(ResizeMode.shortEdge)
                Text(l10n.resizeScale).tag(ResizeMode.scale)
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            HStack(spacing: 10) {
                Slider(
                    value: valueBinding,
                    in: Double(mode.range.lowerBound)...Double(mode.range.upperBound)
                )

                HStack(spacing: 3) {
                    TextField(
                        "",
                        value: Binding(
                            get: { currentValue },
                            set: { newVal in
                                values[mode] = min(max(newVal, mode.range.lowerBound), mode.range.upperBound)
                            }
                        ),
                        format: .number
                    )
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 60)
                    .multilineTextAlignment(.trailing)

                    Text(mode.unit)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .frame(width: 18, alignment: .leading)
                }
            }

            Divider()

            HStack {
                Button(l10n.resizeClear) {
                    store.clearBatchResize()
                    isPresented = false
                }
                .disabled(!store.resizeOptions.enabled)

                Spacer()

                Button(l10n.resizeApply) {
                    store.applyBatchResize(ResizeOptions(enabled: true, mode: mode, value: currentValue))
                    isPresented = false
                }
                .buttonStyle(.glassProminent)
            }
        }
        .padding(16)
        .frame(minWidth: 310)
        .onAppear {
            mode = store.resizeOptions.mode
            values[store.resizeOptions.mode] = store.resizeOptions.value
        }
    }
}
