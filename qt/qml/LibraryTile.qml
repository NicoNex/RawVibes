import QtQuick
import QtQuick.Controls
import QtQuick.Controls.impl
import RawVibes

// A folder or a photo of the library's grid.
Item {
    id: tile
    // `path` for a folder; `id`, `name` and `rating` for a photo.
    property var entry: ({})
    property bool folder: false
    property bool picked: false
    property bool current: false
    signal clicked(bool shift)
    signal opened()
    Accessible.role: Accessible.Button
    Accessible.name: (tile.entry.name || "") + (tile.picked ? ", " + Store.tr("Selected") : "")
    Accessible.onPressAction: tile.clicked(false)
    Rectangle {
        anchors { fill: parent; margins: 4 }
        radius: Theme.radiusLarge
        color: tile.picked ? Qt.alpha(Theme.accent, 0.18) : (hover.hovered ? Theme.raised : "transparent")
        border.color: tile.picked ? Theme.accent : (tile.current ? Theme.dim : "transparent")
        border.width: 2
        Image {
            visible: !tile.folder
            anchors { fill: parent; margins: 8; bottomMargin: 44 }
            source: tile.folder || !tile.entry.id ? "" : Store.img("small/" + tile.entry.id)
            fillMode: Image.PreserveAspectFit
            cache: false
            retainWhileLoading: true
        }
        IconImage {
            visible: tile.folder
            anchors { horizontalCenter: parent.horizontalCenter; verticalCenter: parent.verticalCenter; verticalCenterOffset: -18 }
            source: "qrc:/icons/folder-symbolic.svg"; sourceSize: Qt.size(72, 72); color: Theme.accent
        }
        Label {
            id: caption
            anchors { left: parent.left; right: parent.right; bottom: stars.top; leftMargin: 8; rightMargin: 8 }
            text: tile.entry.name || ""
            horizontalAlignment: Text.AlignHCenter; elide: Text.ElideMiddle
            color: Theme.text; font.pixelSize: Theme.caption
        }
        Label {
            id: stars
            anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 6 }
            text: tile.entry.rating ? "★".repeat(tile.entry.rating) : " "
            color: Theme.accent; font.pixelSize: Theme.small
        }
        Rectangle {
            visible: !tile.folder && (tile.picked || hover.hovered)
            anchors { top: parent.top; right: parent.right; margins: 8 }
            width: 24; height: 24; radius: 12
            color: tile.picked ? Theme.accent : Qt.rgba(0, 0, 0, 0.55)
            IconImage { anchors.centerIn: parent; source: "qrc:/icons/object-select-symbolic.svg"; sourceSize: Qt.size(14, 14); color: tile.picked ? Theme.accentInk : Theme.text }
        }
    }
    HoverHandler { id: hover }
    ToolTip.visible: hover.hovered && caption.truncated; ToolTip.text: tile.entry.name || ""; ToolTip.delay: 700
    TapHandler {
        // A click picks, with Shift all up to it; two show the photo large (picked and unpicked on the way).
        acceptedModifiers: Qt.NoModifier
        onTapped: tile.clicked(false)
        onDoubleTapped: tile.opened()
    }
    TapHandler { acceptedModifiers: Qt.ControlModifier; onTapped: tile.clicked(false) }
    TapHandler { acceptedModifiers: Qt.ShiftModifier; onTapped: tile.clicked(true) }
}
