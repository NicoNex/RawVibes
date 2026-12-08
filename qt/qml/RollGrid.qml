pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import RawVibes

// Every filmstrip photo at once, each through its own grade: pick one to edit it.
Rectangle {
    id: grid
    readonly property var roll: Store.roll
    readonly property var shown: Store.rollShown
    color: Theme.canvas
    GridView {
        id: g
        WheelScroll {}
        anchors { fill: parent; margins: 16 }
        readonly property int cols: Math.max(2, Math.min(Math.floor(width / 240), Math.ceil(Math.sqrt(grid.shown.length * width / Math.max(1, height)))))
        cellWidth: width / cols
        cellHeight: cellWidth * 0.72
        model: grid.shown.length
        readonly property int rows: Math.ceil(height / cellHeight) + 1
        Binding { target: Store; property: "gridSeen"; value: grid.visible ? Store.rollIds(Math.floor((g.contentY - g.originY) / g.cellHeight) * g.cols, g.rows * g.cols) : "[]" }
        clip: true
        delegate: Item {
            id: cell
            required property int index
            readonly property int at: grid.shown[index]
            readonly property var it: grid.roll[at] || ({})
            width: g.cellWidth; height: g.cellHeight
            Rectangle {
                anchors { fill: parent; margins: 6 }
                radius: Theme.radius
                color: Theme.panel
                border.color: cell.it.active ? Theme.accent : (h.hovered ? Theme.line : "transparent")
                border.width: 2
                Image {
                    anchors { fill: parent; margins: 4; bottomMargin: parent.height - caption.y + anchors.margins }
                    source: Store.img("roll/" + cell.it.id)
                    fillMode: Image.PreserveAspectFit
                    cache: false
                    retainWhileLoading: true
                }
                Label {
                    id: caption
                    anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 5 }
                    text: (cell.it.name || "") + (cell.it.rating ? "  " + "★".repeat(cell.it.rating) : "")
                    color: Theme.dim; font.pixelSize: Theme.small; elide: Text.ElideMiddle
                }
                HoverHandler { id: h }
                TapHandler { onTapped: { Store.cmd("rollSelect", { i: cell.at }); Store.cmd("grid", { on: false }) } }
            }
        }
    }
}
