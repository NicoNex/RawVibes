import SwiftUI

@main
struct RawVibesApp: App {
    @State private var engine = Engine.shared
    @Environment(\.scenePhase) private var phase
    #if os(macOS)
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    #endif

    /// Before any view asks for a translation: `tr` keeps what it gets.
    init() { Engine.shared.start() }

    var body: some Scene {
        WindowGroup {
            Root()
                .environment(engine)
                #if os(macOS)
                .frame(minWidth: 960, minHeight: 600)
                #endif
        }
        .onChange(of: phase) { if phase != .active { engine.save() } }
        #if os(macOS)
        .windowToolbarStyle(.unified)
        #endif
        .commands { EditorCommands(engine: engine) }

        #if os(macOS)
        Settings {
            PreferencesView().environment(engine).frame(width: 520)
        }
        #endif
    }
}

#if os(macOS)
final class AppDelegate: NSObject, NSApplicationDelegate {
    /// No tabs, whose "+" opens a second window on the one editor.
    func applicationWillFinishLaunching(_ notification: Notification) { NSWindow.allowsAutomaticWindowTabbing = false }

    func applicationWillTerminate(_ notification: Notification) {
        Engine.shared.shutdown()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    /// Debugging aid, as Qt's `--shot`: `RAWVIBES_SHOT=<file.png>` saves the window after `RAWVIBES_WAIT` seconds
    /// (default 6), then quits; `RAWVIBES_DO=<command>:<json>;…` runs commands first, a second apart, and `RAWVIBES_PANEL=<height>`
    /// saves the inspector alone, that tall, instead of the window (or its sheet). No screen recording needed.
    func applicationDidFinishLaunching(_ notification: Notification) {
        let env = ProcessInfo.processInfo.environment
        guard let shot = env["RAWVIBES_SHOT"] else { return }
        let wait = Double(env["RAWVIBES_WAIT"] ?? "") ?? 6
        // Each command a second after the one before: what it opens has time to load.
        for (i, c) in (env["RAWVIBES_DO"] ?? "").split(separator: ";").enumerated() {
            let p = c.split(separator: ":", maxSplits: 1).map(String.init)
            DispatchQueue.main.asyncAfter(deadline: .now() + 2 + Double(i)) {
                Engine.shared.cmd(p[0], JSON.parse(p.count > 1 ? p[1] : "{}").any as? [String: Any] ?? [:])
            }
        }
        // Laid out a while before it is saved, for what it loads to arrive.
        let panel: NSView? = Double(env["RAWVIBES_PANEL"] ?? "").map { tall in
            let panel = NSHostingView(rootView: Inspector().environment(Engine.shared))
            panel.frame = NSRect(x: 0, y: 0, width: 400, height: tall)
            panel.appearance = NSAppearance(named: .darkAqua)
            return panel
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + wait) {
            let window = NSApp.windows.first(where: \.isVisible)
            guard let view = panel ?? (window?.attachedSheet ?? window)?.contentView?.superview,
                  let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
                print("rawvibes: no window to save; windows: \(NSApp.windows)")
                return NSApp.terminate(nil)
            }
            view.cacheDisplay(in: view.bounds, to: rep)
            do { try rep.representation(using: .png, properties: [:])?.write(to: URL(filePath: shot)) } catch { print("rawvibes: \(error)") }
            NSApp.terminate(nil)
        }
    }

    /// Photos opened from the Finder, or dropped on the Dock icon.
    func application(_ application: NSApplication, open urls: [URL]) {
        Engine.shared.cmd("rollAdd", ["paths": urls.map(\.path)])
    }
}
#endif

/// The library or the editor, and over both the editor's dialogs and messages.
struct Root: View {
    @Environment(Engine.self) private var engine
    @State private var resumed = false
    @AppStorage("appearance") private var appearance = "system"

    /// Light, dark or the system's: set on the app (Mac) or its windows (iPad), which `preferredColorScheme(nil)`
    /// does not reliably hand back to the system.
    private func applyAppearance() {
        #if os(macOS)
        NSApp.appearance = appearance == "system" ? nil : NSAppearance(named: appearance == "dark" ? .darkAqua : .aqua)
        #else
        let style: UIUserInterfaceStyle = appearance == "system" ? .unspecified : appearance == "dark" ? .dark : .light
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            scene.windows.forEach { $0.overrideUserInterfaceStyle = style }
        }
        #endif
    }

    var body: some View {
        ZStack {
            if engine.s["library"].bool {
                LibraryView()
                    .transition(.opacity)
            } else {
                EditorView()
                    .transition(.opacity)
            }
        }
        .animation(.smooth(duration: 0.35), value: engine.s["library"].bool)
        .overlay(alignment: .bottom) { ToastStack() }
        .modifier(DialogHost())
        .onChange(of: appearance, initial: true) { applyAppearance() }
        #if os(iOS)
        // The iPad locking itself would suspend a long export.
        .onChange(of: engine.s["export"]["busy"].bool) { _, busy in UIApplication.shared.isIdleTimerDisabled = busy }
        #endif
        .task {
            // Started with no photos: back to where it was closed (Qt does the same after 500 ms, for the Finder's).
            try? await Task.sleep(for: .milliseconds(400))
            if !resumed, engine.s["library"].bool, engine.library["dir"].isNull {
                resumed = true
                engine.cmd("libraryResume")
            }
        }
        .onOpenURL { url in
            Access.keep([url])
            engine.cmd("rollAdd", ["paths": [url.path]])
        }
    }
}
