import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import RawVibes

// The circle in a photo's corner that picks it: a tick once it is.
AbstractButton {
    id: circle
    property bool picked: false
    property int size: 26
    width: size; height: size
    hoverEnabled: true
    focusPolicy: Qt.NoFocus  // Space picks
    Accessible.name: Store.tr("Select or unselect the photo")
    Accessible.checkable: true
    Accessible.checked: picked
    ToolTip.visible: hovered; ToolTip.text: Accessible.name; ToolTip.delay: 700
    background: Rectangle {
        radius: width / 2
        color: circle.picked ? Theme.accent : Qt.rgba(0, 0, 0, circle.hovered ? 0.6 : 0.35)
        border { width: circle.picked ? 0 : 2; color: Qt.rgba(1, 1, 1, circle.hovered ? 1 : 0.75) }
    }
    contentItem: Item {
        IconImage {
            anchors.centerIn: parent
            visible: circle.picked || circle.hovered
            source: "qrc:/icons/object-select-symbolic.svg"; sourceSize: Qt.size(circle.size * 0.55, circle.size * 0.55)
            color: circle.picked ? Theme.accentInk : "white"
        }
    }
}
