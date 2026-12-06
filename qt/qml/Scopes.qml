import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Shapes
import QtCore
import RawVibes

// Histogram, waveform or vectorscope of the graded photo; a grip underneath sets the height.
ColumnLayout {
    id: sc
    readonly property var s: Store.s
    property int kind: 0
    spacing: 6
    Settings { id: saved; category: "scopes"; property int height: 110; property int kind: 0 }
    Component.onCompleted: kind = saved.kind
    RowLayout {
        Layout.fillWidth: true
        Toggles {
            Layout.fillWidth: true
            model: [Store.tr("Histogram"), Store.tr("Waveform"), Store.tr("Vectorscope")]
            current: sc.kind
            onPicked: (i) => { sc.kind = i; saved.kind = i }
        }
        Icon {
            visible: sc.kind === 2
            name: "avatar-default"
            tip: Store.tr("Skin tone line (K)")
            checkable: true
            checked: sc.s.skin === true
            onClicked: Store.cmd("skin", { on: !sc.s.skin })
        }
    }
    Rectangle {
        Layout.fillWidth: true
        Layout.preferredHeight: saved.height
        color: Theme.canvas
        radius: Theme.radius
        clip: true
        Image {
            anchors.fill: parent
            anchors.margins: 1
            // Hidden (LUT Lab, the LUT browser): no frame fetched.
            source: sc.visible ? Store.img(["hist", "wave", "vec"][sc.kind]) : ""
            fillMode: sc.kind === 2 ? Image.PreserveAspectFit : Image.Stretch
            cache: false
            retainWhileLoading: true
            // The skin tone line: 123° from +Cb, between red and yellow; skin of any ethnicity lands on it.
            Shape {
                id: skin
                visible: sc.kind === 2 && sc.s.skin === true
                anchors.centerIn: parent
                width: Math.min(parent.paintedWidth, parent.paintedHeight); height: width
                ShapePath {
                    strokeColor: Qt.rgba(1, 0.82, 0.62, 0.9); strokeWidth: 1.5; strokeStyle: ShapePath.DashLine
                    dashPattern: [3, 2]; fillColor: "transparent"
                    startX: skin.width / 2; startY: skin.height / 2
                    PathLine { x: skin.width / 2 * (1 + Math.cos(123 * Math.PI / 180)); y: skin.height / 2 * (1 - Math.sin(123 * Math.PI / 180)) }
                }
            }
        }
    }
    Item {
        Layout.fillWidth: true
        Layout.preferredHeight: 8
        Rectangle { anchors.centerIn: parent; width: 36; height: 3; radius: height / 2; color: grip.containsMouse || grip.pressed ? Theme.dim : Theme.line }
        MouseArea {
            id: grip
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.SizeVerCursor
            // Inside the sidebar's Flickable: without this, a vertical drag hands the mouse to the scroll.
            preventStealing: true
            property real y0
            property int h0
            onPressed: (e) => { grip.y0 = grip.mapToGlobal(e.x, e.y).y; grip.h0 = saved.height }
            onPositionChanged: (e) => { if (grip.pressed) saved.height = Math.max(50, Math.min(320, grip.h0 + grip.mapToGlobal(e.x, e.y).y - grip.y0)) }
        }
        ToolTip.visible: grip.containsMouse && !grip.pressed
        ToolTip.text: Store.tr("Drag to resize")
        ToolTip.delay: 800
    }
}
