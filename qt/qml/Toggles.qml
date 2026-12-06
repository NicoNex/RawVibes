pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// A segmented choice: one of `model` (strings), `current` its index.
Rectangle {
    id: seg
    property list<string> model
    property int current: 0
    signal picked(int index)
    implicitHeight: 28
    implicitWidth: row.implicitWidth + 2 * row.anchors.margins
    radius: Theme.radius
    color: Theme.canvas
    border.color: Theme.line
    RowLayout {
        id: row
        anchors { fill: parent; margins: 2 }
        spacing: 2
        Repeater {
            model: seg.model
            AbstractButton {
                id: b
                required property string modelData
                required property int index
                Layout.fillWidth: true
                Layout.fillHeight: true
                checked: index === seg.current
                focusPolicy: Qt.StrongFocus
                Accessible.name: modelData
                onClicked: seg.picked(index)
                contentItem: Label {
                    text: b.modelData
                    elide: Text.ElideRight
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    color: b.checked ? Theme.accentInk : Theme.dim
                    font.pixelSize: Theme.caption
                    font.weight: b.checked ? Font.DemiBold : Font.Normal
                    leftPadding: 8; rightPadding: 8
                }
                background: Rectangle {
                    radius: Theme.radius - row.anchors.margins
                    color: b.checked ? Theme.accent : (b.hovered ? Theme.raised : "transparent")
                    border.color: b.visualFocus ? Theme.text : "transparent"
                }
            }
        }
    }
}
