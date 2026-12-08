pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import RawVibes

// Five stars to click: `rated` says which was.
Row {
    id: stars
    property int rating: 0
    property int starHeight: Theme.control
    property bool focusable: true
    signal rated(int n)
    Repeater {
        model: 5
        AbstractButton {
            id: star
            required property int index
            readonly property bool lit: star.index < stars.rating
            width: 20; height: stars.starHeight
            hoverEnabled: true
            focusPolicy: stars.focusable ? Qt.StrongFocus : Qt.NoFocus
            Accessible.name: Store.tr("Stars") + " " + (star.index + 1)
            onClicked: stars.rated(star.index + 1)
            contentItem: Text {
                text: star.lit ? "★" : "☆"
                color: star.lit ? Theme.accent : (star.hovered ? Theme.text : Theme.dim)
                font.pixelSize: 15
                horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
            }
            background: Rectangle { radius: Theme.radius; color: "transparent"; border.color: star.visualFocus ? Theme.accent : "transparent" }
        }
    }
}
