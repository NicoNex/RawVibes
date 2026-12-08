import QtQuick
import RawVibes

// The window's own buttons, in a header bar that is its title bar.
Row {
    id: row
    required property var win
    visible: win.ownFrame
    leftPadding: 8
    spacing: 4
    Icon { name: "window-minimize"; tip: Store.tr("Minimize"); onClicked: row.win.showMinimized() }
    Icon {
        name: row.win.maximized ? "window-restore" : "window-maximize"
        tip: row.win.maximized ? Store.tr("Restore") : Store.tr("Maximize")
        onClicked: row.win.toggleMaximized()
    }
    Icon { name: "window-close"; tip: Store.tr("Close"); onClicked: row.win.close() }
}
