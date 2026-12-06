import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// A setting that is on or off: title, optional subtitle, and the switch.
RowLayout {
    id: r
    property string title
    property string subtitle
    property bool checked
    signal toggled(bool on)
    Layout.fillWidth: true
    spacing: 8
    opacity: enabled ? 1 : 0.4
    ColumnLayout {
        Layout.fillWidth: true
        spacing: 1
        Label { text: r.title; color: Theme.text; font.pixelSize: Theme.body; wrapMode: Text.Wrap; Layout.fillWidth: true }
        Label {
            visible: r.subtitle !== ""
            text: r.subtitle; color: Theme.dim; font.pixelSize: Theme.small
            wrapMode: Text.Wrap; Layout.fillWidth: true
        }
    }
    Switch {
        id: sw
        checked: r.checked
        Accessible.name: r.title
        // A toggle sets `checked` itself; if the backend ignores it, r.checked never changes and the binding never re-runs.
        onToggled: { r.toggled(checked); resync.restart() }
        Timer { id: resync; interval: 300; onTriggered: sw.checked = Qt.binding(() => r.checked) }
        indicator: Rectangle {
            implicitWidth: 34; implicitHeight: 18; radius: height / 2
            x: sw.leftPadding; y: sw.height / 2 - height / 2
            color: sw.checked ? Theme.accent : Theme.line
            border.color: sw.visualFocus ? Theme.text : "transparent"
            Rectangle {
                x: sw.checked ? parent.width - width - y : y; y: 2
                width: parent.height - 2 * y; height: width; radius: width / 2
                color: sw.checked ? Theme.accentInk : Theme.text
                Behavior on x { NumberAnimation { duration: 100 } }
            }
        }
    }
}
