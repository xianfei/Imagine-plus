import AppKit
import SwiftUI

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var isPromptingQuit = false

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        Task { @MainActor in
            AppStore.shared.importURLs(urls)
        }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        let store = AppStore.shared
        guard store.unsavedCount > 0 else { return .terminateNow }
        guard !isPromptingQuit else { return .terminateCancel }

        isPromptingQuit = true
        defer { isPromptingQuit = false }

        let l10n = store.l10n
        let alert = NSAlert()
        alert.messageText = l10n.unsavedQuitTitle
        alert.informativeText = l10n.unsavedQuitMessage
        alert.alertStyle = .warning
        alert.addButton(withTitle: l10n.quitAnyway)
        alert.addButton(withTitle: l10n.cancel)

        let response = alert.runModal()
        return response == .alertFirstButtonReturn ? .terminateNow : .terminateCancel
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        // Quit-on-close is intercepted BEFORE the main window closes via
        // WindowCloseDelegateProxy so canceling the unsaved-changes alert
        // keeps the window open and never double-prompts.
        false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag {
            NSApp.windows.first(where: { $0.canBecomeMain })?.makeKeyAndOrderFront(nil)
        }
        return true
    }
}

@main
struct ImagineMacApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @State private var store = AppStore.shared

    private var language: AppLanguage { store.preferences.language.resolved }

    var body: some Scene {
        WindowGroup("Imagine+") {
            ContentView()
                .environment(store)
                .environment(\.locale, Locale(identifier: language.rawValue))
                .environment(\.layoutDirection, language.isRTL ? .rightToLeft : .leftToRight)
        }
        .windowStyle(.automatic)
        .windowToolbarStyle(.unified(showsTitle: false))
        .defaultSize(width: 960, height: 660)
        .commands {
            ImagineCommands(store: store)
        }

        Settings {
            SettingsView()
                .environment(store)
                .environment(\.locale, Locale(identifier: language.rawValue))
                .environment(\.layoutDirection, language.isRTL ? .rightToLeft : .leftToRight)
        }
    }
}

struct ImagineCommands: Commands {
    let store: AppStore

    private var l10n: L10n { store.l10n }

    var body: some Commands {
        CommandGroup(after: .appInfo) {
            Button(l10n.checkForUpdatesNow) {
                Task {
                    await store.checkForUpdates(source: .menu)
                }
            }
            .disabled(store.isCheckingForUpdates)
        }

        CommandGroup(replacing: .newItem) {
            Button(l10n.addFiles) {
                store.openFilesPanel()
            }
            .keyboardShortcut("o", modifiers: .command)

            Button(l10n.addFolder) {
                store.openFolderPanel()
            }
            .keyboardShortcut("o", modifiers: [.command, .shift])

            Divider()

            Button(l10n.saveOverwrite) {
                store.saveTasks(store.savableTasks, type: .over)
            }
            .keyboardShortcut("s", modifiers: .command)
            .disabled(store.savableTasks.isEmpty)

            Button(l10n.saveNewName) {
                store.saveTasks(store.savableTasks, type: .newName)
            }
            .keyboardShortcut("s", modifiers: [.command, .shift])
            .disabled(store.savableTasks.isEmpty)

            Button(l10n.saveNewDir) {
                store.saveTasks(store.savableTasks, type: .newDir)
            }
            .keyboardShortcut("e", modifiers: [.command, .shift])
            .disabled(store.savableTasks.isEmpty)

            Divider()

            Button(l10n.clearAll) {
                store.clearAllTasks()
            }
            .keyboardShortcut(.delete, modifiers: [.command, .shift])
            .disabled(store.tasks.isEmpty)
        }
    }
}
