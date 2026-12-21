import AppKit
import SwiftUI

@main
@MainActor
struct SuperflowApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    @State private var settings: AppSettings
    @State private var store: Store
    @State private var sounds: SoundPlayer
    @State private var permissions = PermissionsModel()
    @State private var navigation = NavigationModel()

    init() {
        AppFont.register()
        let settings = AppSettings()
        _settings = State(initialValue: settings)
        _store = State(initialValue: Store())
        _sounds = State(initialValue: SoundPlayer(settings: settings))
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(settings)
                .environment(store)
                .environment(sounds)
                .environment(permissions)
                .environment(navigation)
                .preferredColorScheme(.dark)
                .background(WindowConfigurator())
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentMinSize)
        .defaultSize(width: 820, height: 560)
        .commands {
            CommandGroup(replacing: .newItem) {}
            CommandGroup(replacing: .appSettings) {
                Button("Settings…") {
                    NotificationCenter.default.post(name: .superflowNavigate, object: "settings")
                }
                .keyboardShortcut(",", modifiers: .command)
            }
            CommandMenu("Go") {
                Button("Dashboard") {
                    NotificationCenter.default.post(name: .superflowNavigate, object: "dashboard")
                }
                .keyboardShortcut("1", modifiers: .command)
                Button("History") {
                    NotificationCenter.default.post(name: .superflowNavigate, object: "history")
                }
                .keyboardShortcut("2", modifiers: .command)
                Button("Settings") {
                    NotificationCenter.default.post(name: .superflowNavigate, object: "settings")
                }
                .keyboardShortcut("3", modifiers: .command)
                Button("Search Dictations") {
                    NotificationCenter.default.post(name: .superflowFocusSearch, object: nil)
                }
                .keyboardShortcut("f", modifiers: .command)
            }
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        AppFont.register()
        NSApp.appearance = NSAppearance(named: .darkAqua)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

struct WindowConfigurator: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView {
        let view = NSView(frame: .zero)
        DispatchQueue.main.async {
            guard let window = view.window else { return }
            window.title = "Superflow"
            window.titleVisibility = .hidden
            window.titlebarAppearsTransparent = true
            window.titlebarSeparatorStyle = .none
            window.styleMask.insert(.fullSizeContentView)
            window.isMovableByWindowBackground = false
            window.backgroundColor = .black
            window.isOpaque = true
            window.minSize = NSSize(width: 760, height: 520)
            window.setFrameAutosaveName("SuperflowMain")
            window.toolbar = nil
            window.collectionBehavior.insert(.fullScreenPrimary)
        }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}
}
