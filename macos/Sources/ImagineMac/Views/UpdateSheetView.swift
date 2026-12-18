import AppKit
import SwiftUI

struct UpdateSheetView: View {
    let update: UpdateInfo
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private var l10n: L10n { store.l10n }

    var body: some View {
        ZStack {
            LiquidCanvasBackground()

            VStack(spacing: 20) {
                // Header: App icon + Title + Version pill
                VStack(spacing: 12) {
                    ZStack {
                        Circle()
                            .fill(
                                LinearGradient(
                                    colors: [.blue.opacity(0.32), .purple.opacity(0.28)],
                                    startPoint: .topLeading,
                                    endPoint: .bottomTrailing
                                )
                            )
                            .frame(width: 82, height: 82)
                            .blur(radius: 14)

                        Image(nsImage: NSApp.applicationIconImage)
                            .resizable()
                            .interpolation(.high)
                            .frame(width: 68, height: 68)
                            .shadow(color: .black.opacity(0.18), radius: 10, y: 4)
                    }

                    VStack(spacing: 6) {
                        HStack(spacing: 8) {
                            Text(l10n.updateAvailableTitle)
                                .font(.system(size: 20, weight: .bold, design: .rounded))

                            if update.isSimulated {
                                Text(l10n.simulatedTag)
                                    .font(.system(size: 10, weight: .semibold, design: .rounded))
                                    .foregroundStyle(.orange)
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 3)
                                    .background(Color.orange.opacity(0.15), in: Capsule())
                            }
                        }

                        HStack(spacing: 8) {
                            Text("v\(UpdateInfo.currentAppVersion)")
                                .font(.system(size: 12, weight: .medium, design: .monospaced))
                                .foregroundStyle(.secondary)

                            Image(systemName: "arrow.right")
                                .font(.system(size: 10, weight: .semibold))
                                .foregroundStyle(.tertiary)

                            Text("v\(update.version)")
                                .font(.system(size: 12, weight: .bold, design: .monospaced))
                                .foregroundStyle(Color.accentColor)
                                .padding(.horizontal, 9)
                                .padding(.vertical, 3)
                                .background(Color.accentColor.opacity(0.14), in: Capsule())

                            if let date = update.publishedDate {
                                Text("·")
                                    .foregroundStyle(.tertiary)
                                Text(date)
                                    .font(.system(size: 11.5, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                .padding(.top, 6)

                // Release notes glass card
                VStack(alignment: .leading, spacing: 8) {
                    Text(l10n.releaseNotesTitle)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 4)

                    ScrollView {
                        Text(update.notes.isEmpty ? update.title : update.notes)
                            .font(.system(size: 13))
                            .lineSpacing(5)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .textSelection(.enabled)
                            .padding(14)
                    }
                    .frame(height: 156)
                    .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                }

                // Bottom Liquid Glass action bar
                GlassEffectContainer(spacing: 12) {
                    HStack(spacing: 12) {
                        Button {
                            dismiss()
                        } label: {
                            Text(l10n.remindLater)
                                .font(.system(size: 13, weight: .medium))
                                .frame(minWidth: 92)
                                .padding(.vertical, 3)
                        }
                        .buttonStyle(.glass)
                        .controlSize(.large)
                        .keyboardShortcut(.cancelAction)

                        Spacer()

                        Button {
                            store.openUpdateDownloadPage()
                        } label: {
                            Label(l10n.downloadUpdate, systemImage: "arrow.down.circle.fill")
                                .font(.system(size: 13.5, weight: .semibold))
                                .padding(.horizontal, 8)
                                .padding(.vertical, 3)
                        }
                        .buttonStyle(.glassProminent)
                        .controlSize(.large)
                        .keyboardShortcut(.defaultAction)
                    }
                }
            }
            .padding(24)
        }
        .frame(width: 460, height: 420)
    }
}
