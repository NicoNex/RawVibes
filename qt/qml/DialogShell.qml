import QtQuick
import QtQuick.Controls.Basic
import RawVibes

// Every dialog's frame: modal, centred, the panel colour, a heading.
Dialog {
    id: shell
    modal: true
    anchors.centerIn: Overlay.overlay
    background: Rectangle { color: Theme.panel; radius: Theme.radiusDialog; border.color: Theme.line }
    header: Label {
        text: shell.title
        visible: text !== ""
        color: Theme.text; font.pixelSize: Theme.title; font.weight: Font.DemiBold
        padding: 20; bottomPadding: 8
    }
}
