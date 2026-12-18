import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct ContentView: View {
    @Environment(AppStore.self) private var store
    @Environment(\.openSettings) private var openSettings
    @State private var showResizePopover: Bool = false

    private var l10n: L10n { store.l10n }

    private let gridColumns: [GridItem] = [
        GridItem(.adaptive(minimum: 228, maximum: 280), spacing: 18),
    ]

    var body: some View {
        @Bindable var store = store
        let compareTask = store.activeCompareTask

        ZStack {
            // Keep main canvas mounted so returning from the detail page preserves scroll position
            ZStack {
                LiquidCanvasBackground()

                if store.tasks.isEmpty {
                    emptyDropCanvas
                } else {
                    taskGridCanvas
                }

                // Floating Liquid Glass summary bar at the bottom
                if !store.tasks.isEmpty && store.preferences.showOutputTotal {
                    VStack {
                        Spacer()
                        floatingSummaryBar
                    }
                    .padding(.bottom, 18)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .opacity(compareTask == nil ? 1 : 0)
            .allowsHitTesting(compareTask == nil)

            if let compareTask {
                CompareSheetView(task: compareTask)
                    .transition(.opacity)
            }

            // Drag-over Liquid Glass highlight overlay
            if store.isDropTargeted {
                dropOverlay
                    .transition(.opacity.combined(with: .scale(scale: 0.97)))
            }

            // Busy HUD (importing / saving)
            if store.isImporting || store.isSaving {
                busyHUD
                    .zIndex(30)
            }

            // Floating Liquid Glass toast notification
            if let message = store.toastMessage {
                VStack {
                    Spacer()
                    Text(message)
                        .font(.system(size: 12.5, weight: .semibold))
                        .padding(.horizontal, 16)
                        .padding(.vertical, 9)
                        .glassEffect(.regular, in: .capsule)
                        .shadow(color: .black.opacity(0.18), radius: 12, y: 4)
                        .padding(.bottom, store.tasks.isEmpty ? 26 : 82)
                }
                .allowsHitTesting(false)
                .transition(.move(edge: .bottom).combined(with: .opacity))
                .zIndex(40)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: store.activeCompareTaskID)
        .animation(.easeInOut(duration: 0.2), value: store.isDropTargeted)
        .onDrop(of: [.fileURL], isTargeted: Binding(
            get: { store.isDropTargeted },
            set: { store.isDropTargeted = $0 }
        )) { providers in
            handleDrop(providers: providers)
        }
        .toolbar {
            toolbarContent
        }
        .toolbarBackgroundVisibility(
            store.tasks.isEmpty || store.activeCompareTask != nil ? .hidden : .automatic,
            for: .windowToolbar
        )
        .background(MainWindowCloseBehaviorObserver())
        .sheet(isPresented: $store.isUpdateSheetPresented) {
            if let update = store.availableUpdate {
                UpdateSheetView(update: update)
                    .environment(store)
            }
        }
        .navigationTitle(store.activeCompareTask?.image.fileName ?? "Imagine+")
        .frame(minWidth: 680, minHeight: 460)
    }

    // MARK: - Native macOS Liquid Glass Toolbar

    @ToolbarContentBuilder
    private var toolbarContent: some ToolbarContent {
        if let compareTask = store.activeCompareTask {
            ToolbarItem(placement: .navigation) {
                Button {
                    store.activeCompareTaskID = nil
                } label: {
                    Label(l10n.back, systemImage: "chevron.left")
                }
                .keyboardShortcut("[", modifiers: .command)
                .help(l10n.back)
            }

            ToolbarItem(placement: .navigation) {
                Text(compareTask.image.fileName)
                    .font(.system(size: 13.5, weight: .semibold))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: 320, alignment: .leading)
                    .padding(.leading, 4)
            }
            .sharedBackgroundVisibility(.hidden)

            ToolbarSpacer(.flexible)

            ToolbarItem(placement: .primaryAction) {
                ToolbarDropdownMenu(
                    systemImage: "square.and.arrow.down",
                    isDisabled: !compareTask.isSavable,
                    helpText: l10n.saveAll,
                    items: [
                        .init(l10n.saveOverwrite) {
                            store.saveTasks([compareTask], type: .over)
                        },
                        .init(l10n.saveNewName) {
                            store.saveTasks([compareTask], type: .newName)
                        },
                        .init(l10n.saveAs) {
                            store.saveTasks([compareTask], type: .saveAs)
                        },
                    ]
                )
            }
            .sharedBackgroundVisibility(.hidden)

            ToolbarSpacer(.fixed, placement: .primaryAction)

            ToolbarItem(placement: .primaryAction) {
                Button {
                    openSettings()
                } label: {
                    Label(l10n.settings, systemImage: "gearshape")
                }
                .help(l10n.settings)
            }
        } else {
            ToolbarItemGroup(placement: .navigation) {
                Button {
                    store.openFilesPanel()
                } label: {
                    Label(l10n.addImages, systemImage: "plus")
                }
                .help(l10n.addFiles)
            }

            ToolbarItem(placement: .navigation) {
                HStack(spacing: 6) {
                    Text("Imagine+")
                        .font(.system(size: 13.5, weight: .semibold))

                    if let update = store.availableUpdate {
                        UpdateIndicatorButton(update: update, l10n: l10n) {
                            store.isUpdateSheetPresented = true
                        }
                    }
                }
                .padding(.leading, 4)
            }
            .sharedBackgroundVisibility(.hidden)

            ToolbarSpacer(.flexible)

            ToolbarItem(placement: .primaryAction) {
                Button {
                    showResizePopover.toggle()
                } label: {
                    Label(
                        l10n.resize,
                        systemImage: store.resizeOptions.enabled
                            ? "arrow.up.left.and.arrow.down.right.circle.fill"
                            : "arrow.up.left.and.arrow.down.right"
                    )
                }
                .popover(isPresented: $showResizePopover, arrowEdge: .bottom) {
                    ResizePopoverView(isPresented: $showResizePopover)
                }
                .help(l10n.resize)
            }

            ToolbarSpacer(.fixed, placement: .primaryAction)

            ToolbarItem(placement: .primaryAction) {
                ToolbarDropdownMenu(
                    systemImage: "trash",
                    isDisabled: store.tasks.isEmpty,
                    helpText: l10n.clearAll,
                    items: [
                        .init(l10n.clearAll, isDisabled: store.tasks.isEmpty) {
                            store.clearAllTasks()
                        },
                        .init(l10n.clearIncreased, isDisabled: store.increasedCount == 0) {
                            store.clearIncreasedTasks()
                        },
                    ]
                )
            }
            .sharedBackgroundVisibility(.hidden)

            ToolbarSpacer(.fixed, placement: .primaryAction)

            ToolbarItem(placement: .primaryAction) {
                ToolbarDropdownMenu(
                    systemImage: "square.and.arrow.down",
                    isDisabled: store.savableTasks.isEmpty,
                    helpText: l10n.saveAll,
                    items: [
                        .init(l10n.saveOverwrite) {
                            store.saveTasks(store.savableTasks, type: .over)
                        },
                        .init(l10n.saveNewName) {
                            store.saveTasks(store.savableTasks, type: .newName)
                        },
                        .init(l10n.saveNewDir) {
                            store.saveTasks(store.savableTasks, type: .newDir)
                        },
                    ]
                )
            }
            .sharedBackgroundVisibility(.hidden)

            ToolbarSpacer(.fixed, placement: .primaryAction)

            ToolbarItem(placement: .primaryAction) {
                Button {
                    openSettings()
                } label: {
                    Label(l10n.settings, systemImage: "gearshape")
                }
                .help(l10n.settings)
            }
        }
    }

    // MARK: - Empty Drop Zone

    private var emptyDropCanvas: some View {
        VStack(spacing: 22) {
            ZStack {
                Circle()
                    .fill(
                        LinearGradient(
                            colors: [.blue.opacity(0.28), .purple.opacity(0.24)],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                    )
                    .frame(width: 96, height: 96)
                    .blur(radius: 14)

                Image(systemName: "photo.on.rectangle.angled")
                    .font(.system(size: 40, weight: .light))
                    .symbolRenderingMode(.hierarchical)
                    .foregroundStyle(.primary)
                    .frame(width: 82, height: 82)
                    .glassEffect(.regular, in: .circle)
            }

            VStack(spacing: 8) {
                Text(l10n.dropTitle)
                    .font(.system(size: 21, weight: .semibold, design: .rounded))

                Text(l10n.dropSubtitle)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 470)
            }

            GlassEffectContainer(spacing: 14) {
                HStack(spacing: 14) {
                    Button {
                        store.openFilesPanel()
                    } label: {
                        Label(l10n.addFiles, systemImage: "plus.circle.fill")
                            .font(.system(size: 14, weight: .semibold))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 4)
                    }
                    .buttonStyle(.glassProminent)
                    .controlSize(.large)

                    Button {
                        store.openFolderPanel()
                    } label: {
                        Label(l10n.addFolder, systemImage: "folder.badge.plus")
                            .font(.system(size: 14, weight: .medium))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 4)
                    }
                    .buttonStyle(.glass)
                    .controlSize(.large)
                }
            }
        }
        .padding(.horizontal, 48)
        .padding(.vertical, 44)
        .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 30, style: .continuous))
        .shadow(color: .black.opacity(0.08), radius: 24, y: 12)
        .padding(32)
    }

    // MARK: - Responsive Card Grid

    private var taskGridCanvas: some View {
        ScrollView {
            LazyVGrid(columns: gridColumns, spacing: 18) {
                ForEach(store.tasks) { task in
                    TaskCardView(task: task)
                }
            }
            .padding(.horizontal, 22)
            .padding(.top, 16)
            .padding(.bottom, store.preferences.showOutputTotal ? 92 : 28)
        }
        .scrollEdgeEffectStyle(.soft, for: .top)
        .scrollEdgeEffectHidden(false, for: .top)
    }

    // MARK: - Floating Liquid Glass Summary Pill

    private var floatingSummaryBar: some View {
        HStack(spacing: 10) {
            Label("\(store.tasks.count) \(l10n.filesLabel)", systemImage: "photo.stack")
                .font(.system(size: 12, weight: .semibold))

            Divider().frame(height: 16)

            HStack(spacing: 5) {
                Text(formatByteCount(store.totalOriginalSize))
                    .foregroundStyle(.secondary)
                Image(systemName: "arrow.right")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(.tertiary)
                Text(formatByteCount(store.totalOptimizedSize))
                    .fontWeight(.semibold)
            }
            .font(.system(size: 12, design: .rounded))

            let saved = store.totalSavedBytes
            let pct = Int((store.totalSavingsRatio * 100).rounded())
            Text(
                saved >= 0
                    ? "\(l10n.savedTotal) \(formatByteCount(UInt64(saved))) (-\(pct)%)"
                    : "+\(formatByteCount(UInt64(-saved))) (+\(abs(pct))%)"
            )
            .font(.system(size: 11.5, weight: .bold, design: .rounded))
            .foregroundStyle(saved >= 0 ? .green : .orange)
            .padding(.horizontal, 9)
            .padding(.vertical, 3)
            .background((saved >= 0 ? Color.green : Color.orange).opacity(0.15), in: Capsule())
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .glassEffect(.regular, in: .capsule)
        .shadow(color: .black.opacity(0.14), radius: 18, y: 8)
    }

    // MARK: - Drag Overlay & Busy HUD

    private var dropOverlay: some View {
        ZStack {
            Color.accentColor.opacity(0.08).ignoresSafeArea()
            VStack(spacing: 12) {
                Image(systemName: "arrow.down.doc.fill")
                    .font(.system(size: 42, weight: .medium))
                    .foregroundStyle(Color.accentColor)
                Text(l10n.dropActiveTitle)
                    .font(.system(size: 20, weight: .bold, design: .rounded))
            }
            .padding(.horizontal, 44)
            .padding(.vertical, 32)
            .glassEffect(.regular.tint(.accentColor), in: RoundedRectangle(cornerRadius: 28, style: .continuous))
        }
        .allowsHitTesting(false)
    }

    private var busyHUD: some View {
        HStack(spacing: 12) {
            ProgressView()
                .controlSize(.small)
            Text(store.isImporting ? l10n.importingBusy : l10n.savingBusy)
                .font(.system(size: 13, weight: .semibold))
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
        .glassEffect(.regular, in: .capsule)
        .shadow(color: .black.opacity(0.18), radius: 16, y: 6)
    }

    // MARK: - Drop Handling

    private func handleDrop(providers: [NSItemProvider]) -> Bool {
        let fileProviders = providers.filter { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }
        guard !fileProviders.isEmpty else { return false }

        Task {
            var urls: [URL] = []
            for provider in fileProviders {
                if let url = await loadFileURL(from: provider) {
                    urls.append(url)
                }
            }
            if !urls.isEmpty {
                store.importURLs(urls)
            }
        }
        return true
    }

    private func loadFileURL(from provider: NSItemProvider) async -> URL? {
        await withCheckedContinuation { continuation in
            provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
                if let data = item as? Data,
                   let url = URL(dataRepresentation: data, relativeTo: nil)
                {
                    continuation.resume(returning: url)
                } else if let url = item as? URL {
                    continuation.resume(returning: url)
                } else {
                    continuation.resume(returning: nil)
                }
            }
        }
    }
}

private struct DropdownMenuEntry {
    let title: String
    let isDisabled: Bool
    let action: @MainActor () -> Void

    init(_ title: String, isDisabled: Bool = false, action: @escaping @MainActor () -> Void) {
        self.title = title
        self.isDisabled = isDisabled
        self.action = action
    }
}

@MainActor
private final class MenuItemClosureTarget: NSObject {
    let action: @MainActor () -> Void
    init(_ action: @escaping @MainActor () -> Void) {
        self.action = action
    }

    @objc func invoke() {
        action()
    }
}

private final class FlippedMenuAnchorView: NSView {
    override var isFlipped: Bool { true }
}

private struct MenuAnchorRepresentable: NSViewRepresentable {
    @Binding var anchorView: NSView?

    func makeNSView(context: Context) -> NSView {
        let view = FlippedMenuAnchorView()
        DispatchQueue.main.async {
            anchorView = view
        }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        if anchorView !== nsView {
            DispatchQueue.main.async {
                anchorView = nsView
            }
        }
    }
}

/// Matches Finder's native Liquid Glass dropdown toolbar capsule: full-size icon
/// aligned with circular toolbar buttons + crisp chevron, with the ENTIRE 54×36
/// capsule clickable to pop up a native AppKit NSMenu cleanly below the button.
private struct ToolbarDropdownMenu: View {
    let systemImage: String
    let isDisabled: Bool
    let helpText: String
    let items: [DropdownMenuEntry]

    @State private var anchorView: NSView?

    var body: some View {
        Button {
            presentMenu()
        } label: {
            HStack(spacing: 5) {
                Image(systemName: systemImage)
                    .font(.system(size: 17.5, weight: .medium))
                Image(systemName: "chevron.down")
                    .font(.system(size: 10.5, weight: .semibold))
            }
            .foregroundStyle(isDisabled ? .tertiary : .primary)
            .frame(width: 54, height: 36)
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .background {
            MenuAnchorRepresentable(anchorView: $anchorView)
                .allowsHitTesting(false)
        }
        .glassEffect(.regular.interactive(!isDisabled), in: .capsule)
        .disabled(isDisabled)
        .help(helpText)
    }

    @MainActor
    private func presentMenu() {
        guard !isDisabled, let anchorView else { return }
        let menu = NSMenu()
        menu.autoenablesItems = false
        var retainedTargets: [MenuItemClosureTarget] = []

        for entry in items {
            let target = MenuItemClosureTarget(entry.action)
            retainedTargets.append(target)
            let item = NSMenuItem(
                title: entry.title,
                action: #selector(MenuItemClosureTarget.invoke),
                keyEquivalent: ""
            )
            item.target = target
            item.representedObject = target
            item.isEnabled = !entry.isDisabled
            menu.addItem(item)
        }

        _ = withExtendedLifetime(retainedTargets) {
            menu.popUp(
                positioning: nil,
                at: NSPoint(x: 0, y: anchorView.bounds.height + 4),
                in: anchorView
            )
        }
    }
}

/// Subtle green update arrow placed directly next to the `Imagine+` title;
/// reveals update details on hover and opens the update sheet on click.
private struct UpdateIndicatorButton: View {
    let update: UpdateInfo
    let l10n: L10n
    let action: () -> Void

    @State private var isHovered: Bool = false

    var body: some View {
        Button(action: action) {
            Image(systemName: "arrow.up.circle.fill")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.green)
                .scaleEffect(isHovered ? 1.14 : 1.0)
                .frame(width: 20, height: 20)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .animation(.easeOut(duration: 0.15), value: isHovered)
        .onHover { hovering in
            isHovered = hovering
        }
        .help("\(l10n.updateBadgeLabel) v\(update.version)")
    }
}

/// Intercepts `windowShouldClose` BEFORE the main window closes by proxying
/// SwiftUI's underlying `NSWindowDelegate`. When `closeBehavior == .quitApp`,
/// triggers `NSApp.terminate(nil)` while keeping the window open so canceling
/// the unsaved-changes confirmation leaves the UI intact without double prompts.
private struct MainWindowCloseBehaviorObserver: NSViewRepresentable {
    func makeCoordinator() -> WindowCloseDelegateProxy { WindowCloseDelegateProxy() }

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        DispatchQueue.main.async {
            context.coordinator.attach(to: view.window)
        }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        DispatchQueue.main.async {
            context.coordinator.attach(to: nsView.window)
        }
    }
}

@MainActor
private final class WindowCloseDelegateProxy: NSObject, NSWindowDelegate {
    private weak var observedWindow: NSWindow?
    nonisolated(unsafe) private weak var originalDelegate: (any NSWindowDelegate)?

    func attach(to window: NSWindow?) {
        guard let window, window !== observedWindow else { return }
        if let existing = window.delegate, existing !== self {
            originalDelegate = existing
        }
        observedWindow = window
        window.delegate = self
    }

    nonisolated override func responds(to aSelector: Selector!) -> Bool {
        if aSelector == #selector(NSWindowDelegate.windowShouldClose(_:)) {
            return true
        }
        if super.responds(to: aSelector) {
            return true
        }
        return originalDelegate?.responds(to: aSelector) ?? false
    }

    nonisolated override func forwardingTarget(for aSelector: Selector!) -> Any? {
        if aSelector == #selector(NSWindowDelegate.windowShouldClose(_:)) {
            return nil
        }
        if let originalDelegate, originalDelegate.responds(to: aSelector) {
            return originalDelegate
        }
        return nil
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if AppStore.shared.preferences.closeBehavior == .quitApp {
            DispatchQueue.main.async {
                NSApp.terminate(nil)
            }
            return false
        }
        return originalDelegate?.windowShouldClose?(sender) ?? true
    }
}
