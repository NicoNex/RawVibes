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
    // Picked or no longer; `range` for all up to it.
    signal toggled(bool range)
    signal opened()
    signal rated(int n)
    signal rested()
    Accessible.role: Accessible.Button
    Accessible.name: (tile.entry.name || "") + (tile.picked ? ", " + Store.tr("Selected") : "")
    Accessible.onPressAction: tile.opened()
    // A click shows the photo large; with Ctrl it picks it, with Shift all up to it. Under the stars and the circle,
    // which take their own clicks (a TapHandler would take them too).
    MouseArea {
        anchors.fill: parent
        onClicked: (e) => {
            if (e.modifiers & Qt.ShiftModifier) tile.toggled(true)
            else if (e.modifiers & Qt.ControlModifier) tile.toggled(false)
            else tile.opened()
        }
    }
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
        // Those of an unrated photo only under the pointer or the keys: a grid of empty stars is noise.
        Loader {
            id: stars
            anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 2 }
            height: 22
            active: !tile.folder && (tile.entry.rating > 0 || hover.hovered || tile.current)
            sourceComponent: Stars {
                starHeight: 22
                focusable: false
                rating: tile.entry.rating || 0
                onRated: (n) => tile.rated(n)
            }
        }
        PickCircle {
            visible: !tile.folder
            anchors { top: parent.top; right: parent.right; margins: 8 }
            picked: tile.picked
            onClicked: tile.toggled(false)
        }
    }
    HoverHandler { id: hover }
    ToolTip.visible: hover.hovered && caption.truncated; ToolTip.text: tile.entry.name || ""; ToolTip.delay: 700
    // Rested on, its large copy is read ahead of the click.
    Timer { interval: 150; running: hover.hovered && !tile.folder; onTriggered: tile.rested() }
}
