import SwiftUI

/// Every keyboard shortcut (`ShortcutsDialog.qml`): the menus show those with a modifier, this also the single keys.
struct ShortcutsView: View {
    static let id = "shortcuts"

    private static let groups: [(name: String, keys: [(shown: String, label: String)])] = [
        ("Choosing photos", [
            ("⌘O", "Open a folder"), ("⌥↑", "Folder above"), ("← → ↑ ↓", "Previous and next photo"), ("↩", "Show the photo large"),
            ("Space", "Select or unselect the photo"), ("⌘A", "Select all"), ("0 – 5", "Stars"), ("esc", "Back to the grid"),
            ("⌘R", "Read the folder again"), ("⌘↩", "Edit the selected photos"),
        ]),
        ("Photo", [
            ("⌘O", "Open Photo"), ("⌘B", "Back to the photos"), ("⌘Z", "Undo"), ("⇧⌘Z", "Redo"), ("⇧⌘C", "Copy edits"), ("⇧⌘V", "Paste edits"),
            ("0 – 5", "Stars"), ("6 – 9", "Colour label: red, yellow, green, blue"), ("G", "Grid of all photos"),
            ("⌘E", "Export photo"), ("⇧⌘E", "Export LUT · 33³ .cube"), ("⌘S", "Save preset"),
        ]),
        ("View", [
            ("⌘0", "Zoom to fit"), ("⌘1", "Actual size"), ("⌘+", "Zoom in"), ("⌘−", "Zoom out"), ("\\", "Before / after"), ("C", "Show clipping"),
            ("K", "Skin tone line"), ("T", "Test chart"), ("⌥⌘F", "Show the filmstrip"), ("⌥⌘I", "Show panel"),
            ("⌥1", "Photo view"), ("⌥2", "Grade view"), ("⌥3", "Masks view"), ("⌥4", "Metadata view"), ("⌥5", "LUT Lab view"),
        ]),
        ("Tools", [
            ("R", "Edit crop"), ("↩", "Apply crop"), ("esc", "Cancel crop"), ("B", "Browse LUTs"), ("⌘F", "Search LUTs"), ("⌘R", "Reload LUTs"),
        ]),
        ("Masks", [
            ("O", "Show the mask overlay"), ("F2", "Rename the mask"), ("⌫", "Delete the mask"), ("[", "Smaller brush"), ("]", "Larger brush"),
            ("A", "Brush follows edges"),
        ]),
    ]

    var body: some View {
        List {
            ForEach(Self.groups, id: \.name) { g in
                Section(tr(g.name)) {
                    ForEach(g.keys, id: \.label) { k in
                        LabeledContent(tr(k.label)) {
                            Text(k.shown == "Space" ? tr("Space") : k.shown)
                                .font(.callout.monospaced().weight(.medium))
                                .foregroundStyle(.primary)
                                .padding(.horizontal, 8).padding(.vertical, 3)
                                .background(.fill.tertiary, in: .rect(cornerRadius: 6))
                        }
                    }
                }
            }
        }
    }
}
