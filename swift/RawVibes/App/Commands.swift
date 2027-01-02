import SwiftUI

/// The menu bar (Mac, and iPad with a keyboard): the Qt interface's shortcuts with modifiers
/// (`qt/qml/Main.qml`, `shortcuts`). Single keys (stars, C, T…) are the editor canvas's, so they never
/// steal typing from a text field.
struct EditorCommands: Commands {
    let engine: Engine
    #if os(macOS)
    @Environment(\.openWindow) private var openWindow
    #endif

    private var s: Doc { engine.s }
    private var inEditor: Bool { !s["library"].bool }
    private func cmd(_ name: String, _ args: [String: Any] = [:]) { engine.cmd(name, args) }

    /// A text field being typed in undoes (or redoes) its own typing; `true` says there is one.
    private func textField(redo: Bool) -> Bool {
        #if os(macOS)
        guard typingField() != nil else { return false }
        return NSApp.sendAction(Selector(redo ? "redo:" : "undo:"), to: nil, from: nil)
        #else
        guard let field = typingField() else { return false }
        if let typing = field.undoManager {
            if redo, typing.canRedo { typing.redo() } else if !redo, typing.canUndo { typing.undo() }
        }
        return true
        #endif
    }

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button(tr("Open Photo…")) { inEditor ? cmd("open") : cmd("libraryChoose") }
                .keyboardShortcut("o")
            Button(tr("Back to the photos")) { cmd("libraryShow") }
                .keyboardShortcut("b")
                .disabled(!inEditor)
            Divider()
            Button((engine.inLab ? tr("Export LUT · 33³ .cube") : tr("Export photo")) + "…") { engine.export() }
                .keyboardShortcut("e")
                .disabled(!inEditor || !engine.canExport)
            Button(tr("The grade as a LUT") + " · 33³ .cube…") { cmd("exportLut", ["format": "cube", "size": 33, "what": "grade"]) }
                .keyboardShortcut("e", modifiers: [.command, .shift])
                .disabled(!inEditor || !s["hasSource"].bool)
            Button(tr("Merge Brackets to HDR…")) { cmd("mergeHdr") }
                .disabled(!inEditor)
        }
        CommandGroup(replacing: .undoRedo) {
            // Never disabled: a text field may have typing to undo where the photo has no edit.
            Button(tr("Undo")) { if !textField(redo: false), inEditor { cmd("undo") } }
                .keyboardShortcut("z")
            Button(tr("Redo")) { if !textField(redo: true), inEditor { cmd("redo") } }
                .keyboardShortcut("z", modifiers: [.command, .shift])
        }
        CommandGroup(after: .pasteboard) {
            Divider()
            Button(tr("Copy Edits")) { cmd("copyEdits") }
                .keyboardShortcut("c", modifiers: [.command, .shift])
                .disabled(!inEditor || !s["hasPhoto"].bool)
            Button(tr("Paste Edits")) { cmd("pasteEdits") }
                .keyboardShortcut("v", modifiers: [.command, .shift])
                .disabled(!inEditor || !s["clipboard"].bool)
            Button(tr("Paste Edits to All Photos")) { cmd("pasteEditsAll") }
                .disabled(!inEditor || !s["clipboard"].bool)
            Button(tr("Reset All Edits")) { cmd("resetAll") }
                .disabled(!inEditor)
            Divider()
            Button(tr("Save preset")) { cmd("presetSave") }
                .keyboardShortcut("s")
                .disabled(!inEditor)
        }
        CommandMenu(tr("Photo")) {
            Group {
                Button(tr("Zoom to fit")) { cmd("zoom", ["cmd": "fit"]) }.keyboardShortcut("0")
                Button(tr("Actual size")) { cmd("zoom", ["cmd": "actual"]) }.keyboardShortcut("1")
                Button(tr("Zoom in")) { cmd("zoom", ["cmd": "in"]) }.keyboardShortcut("+")
                Button(tr("Zoom out")) { cmd("zoom", ["cmd": "out"]) }.keyboardShortcut("-")
                Divider()
                Button(tr("Photo view")) { cmd("tab", ["tab": "photo"]) }.keyboardShortcut("1", modifiers: .option)
                Button(tr("Grade view")) { cmd("tab", ["tab": "grade"]) }.keyboardShortcut("2", modifiers: .option)
                Button(tr("Masks view")) { cmd("tab", ["tab": "masks"]) }.keyboardShortcut("3", modifiers: .option)
                Button(tr("Metadata view")) { cmd("tab", ["tab": "meta"]) }.keyboardShortcut("4", modifiers: .option)
                Button(tr("LUT Lab view")) { cmd("tab", ["tab": "lab"]) }.keyboardShortcut("5", modifiers: .option)
            }
            .disabled(!inEditor)
            Divider()
            Button(tr("Search LUTs")) {
                cmd("tab", ["tab": "grade"])
                cmd("browse", ["on": true])
            }
            .keyboardShortcut("f")
            .disabled(!inEditor)
            // In the library Cmd+R reads the folder again.
            Button(tr("Reload LUTs")) { cmd("reload") }
                .keyboardShortcut("r")
                .disabled(!inEditor)
        }
        #if os(macOS)
        CommandGroup(replacing: .appInfo) {
            Button(tr("About RawVibes")) {
                NSApp.orderFrontStandardAboutPanel(options: [.credits: NSAttributedString(
                    string: About.text + "\nGPL-3.0-or-later\n" + About.site.absoluteString,
                    attributes: [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize), .foregroundColor: NSColor.labelColor])])
            }
        }
        #endif
        CommandGroup(replacing: .help) {
            Button(tr("Keyboard Shortcuts")) {
                #if os(macOS)
                openWindow(id: ShortcutsView.id)
                #else
                engine.showShortcuts = true
                #endif
            }
            .keyboardShortcut("?")
        }
    }
}

#if os(iOS)
extension UIResponder {
    /// The first responder, once an action sent to it has called `noteFirst`.
    fileprivate static weak var first: UIResponder?
    @objc fileprivate func noteFirst() { UIResponder.first = self }
}
#endif

#if os(macOS)
/// The text field being typed in, if any.
func typingField() -> NSText? { NSApp.keyWindow?.firstResponder as? NSText }
#else
/// The text field being typed in, if any.
func typingField() -> UIResponder? {
    UIResponder.first = nil
    UIApplication.shared.sendAction(#selector(UIResponder.noteFirst), to: nil, from: nil, for: nil)
    return UIResponder.first.flatMap { $0 is UITextInput ? $0 : nil }
}
#endif
