pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import RawVibes

// The open photo's stars (a star clicked twice clears them) and colour label.
Row {
    id: marks
    readonly property var s: Store.s
    spacing: 0
    Repeater {
        model: 5
        AbstractButton {
            id: star
            required property int index
            width: 20; height: labelBtn.height
            Accessible.name: Store.tr("Stars") + " " + (star.index + 1)
            onClicked: Store.cmd("rate", { n: star.index + 1, toggle: true })
            contentItem: Text {
                text: star.index < (marks.s.rating || 0) ? "★" : "☆"
                color: star.index < (marks.s.rating || 0) ? Theme.accent : (star.hovered ? Theme.dim : Theme.faint)
                font.pixelSize: 15
                horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
            }
            background: null
        }
    }
    AbstractButton {
        id: labelBtn
        width: Theme.control; height: Theme.control
        Accessible.name: Store.tr("Colour label: {}").replace("{}", marks.s.labelName || "")
        ToolTip.visible: hovered; ToolTip.text: Accessible.name; ToolTip.delay: 600
        onClicked: labelMenu.popup(labelBtn, 0, labelBtn.height)
        contentItem: Item {
            Rectangle { anchors.centerIn: parent; width: 12; height: 12; radius: width / 2; color: Theme.labels[marks.s.label] || Theme.line; border.color: Theme.dim; border.width: marks.s.label === "None" ? 1 : 0 }
        }
        background: Rectangle { radius: height / 2; color: labelBtn.hovered ? Theme.raised : "transparent" }
        Menu {
            id: labelMenu
            Repeater {
                model: Store.c.labels
                MenuItem {
                    required property var modelData
                    text: modelData.name
                    checkable: true
                    checked: marks.s.label === modelData.key
                    onTriggered: Store.cmd("mark", { label: modelData.key })
                }
            }
        }
    }
}
