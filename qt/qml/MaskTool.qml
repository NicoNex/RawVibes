import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import QtQuick.Layouts
import RawVibes

// A shape of the Masks tab to make: its icon over its name. Held while the next press on the photo draws it.
AbstractButton {
    id: tool
    property string tip
    property bool held: false
    property bool ai: false
    Layout.fillWidth: true
    Layout.preferredWidth: 1
    implicitHeight: 54
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    Accessible.name: tip
    ToolTip.visible: hovered; ToolTip.text: tip; ToolTip.delay: 600
    contentItem: IconLabel {
        icon.source: "qrc:/icons/" + tool.icon.name + "-symbolic.svg"
        icon.width: 16; icon.height: 16
        icon.color: tool.held ? Theme.accentInk : Theme.text
        text: tool.text; display: AbstractButton.TextUnderIcon; spacing: 4
        color: tool.held ? Theme.accentInk : Theme.text
        font.pixelSize: Theme.small
    }
    background: Rectangle {
        radius: Theme.radius
        color: tool.held ? Theme.accent : (tool.down || tool.hovered ? Theme.line : Theme.raised)
        border.color: tool.visualFocus ? Theme.accent : "transparent"
    }
    AiBadge { visible: tool.ai; anchors { top: parent.top; right: parent.right; margins: 2 } }
}
