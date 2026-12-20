import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// What AI is up to (view.rs `ai`): a network to download, the download, the work on the photo.
Rectangle {
    id: ai
    property var s: null
    // What starts and stops its download.
    property string command: "deblurModel"
    visible: !!s
    Layout.fillWidth: true
    implicitHeight: column.implicitHeight + 20
    radius: Theme.radius
    color: Theme.raised
    ColumnLayout {
        id: column
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 10 }
        spacing: 8
        Label {
            Layout.fillWidth: true
            text: ai.s ? ai.s.text : ""
            wrapMode: Text.Wrap; textFormat: Text.StyledText
            color: Theme.text; linkColor: Theme.accent; font.pixelSize: Theme.small
            onLinkActivated: (link) => Qt.openUrlExternally(link)
        }
        ProgressBar { visible: !!ai.s && ai.s.fraction !== null; Layout.fillWidth: true; value: ai.s ? ai.s.fraction || 0 : 0; Accessible.name: Store.tr("Progress") }
        Btn { visible: !!ai.s && ai.s.missing; Layout.fillWidth: true; highlighted: true; text: Store.tr("Download"); onClicked: Store.cmd(ai.command, { get: true }) }
        Btn { visible: !!ai.s && ai.s.downloading; Layout.fillWidth: true; text: Store.tr("Cancel"); onClicked: Store.cmd(ai.command, { get: false }) }
    }
}
