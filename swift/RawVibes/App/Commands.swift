import SwiftUI

/// The menu bar (Mac, and iPad with a keyboard): the Qt interface's shortcuts with modifiers
/// (`qt/qml/Main.qml`, `shortcuts`). Single keys (stars, C, T…) are the editor canvas's, so they never
/// steal typing from a text field.
struct EditorCommands: Commands {
    let engine: Engine

    private var s: Doc { engine.s }
    private var inEditor: Bool { !s["library"].bool }
    private func cmd(_ name: String, _ args: [String: Any] = [:]) { engine.cmd(name, args) }

    /// A text field being typed in undoes (or redoes) its own typing; `true` says there is one.
    private func textField(redo: Bool) -> Bool {
        #if os(macOS)
        guard NSApp.keyWindow?.firstResponder is NSText else { return false }
        return NSApp.sendAction(Selector(redo ? "redo:" : "undo:"), to: nil, from: nil)
        #else
        UIResponder.first = nil
        UIApplication.shared.sendAction(#selector(UIResponder.noteFirst), to: nil, from: nil, for: nil)
        guard let field = UIResponder.first, field is UITextInput else { return false }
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
            Button(tr("Export photo") + "…") { cmd("exportPhoto") }
                .keyboardShortcut("e")
                .disabled(!inEditor || !s["hasSource"].bool)
            Button(tr("Export LUT · 33³ .cube") + "…") { cmd("exportLut", ["format": "cube", "size": 33, "what": "grade"]) }
                .keyboardShortcut("e", modifiers: [.command, .shift])
                .disabled(!inEditor)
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
            Button(tr("Reload LUTs")) { cmd("reload") }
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
