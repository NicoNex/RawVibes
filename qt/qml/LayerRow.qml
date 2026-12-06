import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// One entry of a stack (the looks after the grade, or the LUT Lab): on/off, intensity, the signal it expects, order.
Rectangle {
    id: lr
    property var entry
    property int row
    property int count
    property string which: "look"
    property bool flash: false
    Layout.fillWidth: true
    implicitHeight: col.implicitHeight + 2 * col.anchors.margins
    radius: Theme.radius
    color: flash ? Qt.rgba(0.88, 0.63, 0.25, 0.25) : Theme.raised
    Behavior on color { ColorAnimation { duration: 600 } }
    function send(name, args) { args.which = lr.which; args.i = lr.row; Store.cmd(name, args) }
    ColumnLayout {
        id: col
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 8 }
        spacing: 4
        opacity: lr.entry.on ? 1 : 0.5
        RowLayout {
            Layout.fillWidth: true
            CheckBox {
                checked: lr.entry.on === true
                Accessible.name: (lr.entry.on ? Store.tr("Switch off {}") : Store.tr("Switch on {}")).replace("{}", lr.entry.title || "")
                ToolTip.visible: hovered; ToolTip.text: lr.entry.on ? Store.tr("Switch off") : Store.tr("Switch on"); ToolTip.delay: 600
                onToggled: lr.send("layerOn", { on: checked })
            }
            Label {
                text: lr.entry.badge || ""
                color: Theme.dim; font.pixelSize: Theme.tiny; font.weight: Font.Bold
                padding: 2; leftPadding: 4; rightPadding: 4
                background: Rectangle { color: Theme.canvas; radius: 3 }
            }
            Label { text: lr.entry.title || ""; color: Theme.text; elide: Text.ElideMiddle; Layout.fillWidth: true; font.pixelSize: Theme.body }
            Icon { name: "go-up"; tip: Store.tr("Move up"); enabled: lr.row > 0; onClicked: lr.send("layerMove", { up: true }) }
            Icon { name: "go-down"; tip: Store.tr("Move down"); enabled: lr.row < lr.count - 1; onClicked: lr.send("layerMove", { up: false }) }
            Icon { name: "user-trash"; tip: Store.tr("Remove"); onClicked: lr.send("layerRemove", {}) }
        }
        ValueSlider {
            Layout.fillWidth: true
            visible: lr.entry.kind !== "convert"
            label: Store.tr("Intensity"); from: 0; to: 100; neutral: 100; unit: "%"
            value: lr.entry.intensity
            onMoved: (v) => lr.send("layerIntensity", { v: v })
        }
        Caption {
            visible: lr.entry.kind === "grade"
            text: Store.tr("Input: {}").replace("{}", Store.s.sourceProfileName || "")
        }
        RowLayout {
            Layout.fillWidth: true
            visible: lr.entry.kind !== "grade"
            Label {
                text: lr.entry.kind === "convert" ? Store.tr("Convert the signal to") : Store.tr("This LUT was made for:")
                color: Theme.dim; font.pixelSize: Theme.small
            }
            Choice {
                Layout.fillWidth: true
                model: Store.c.profileNames
                currentIndex: lr.entry.inputIndex
                onActivated: (i) => lr.send("layerProfile", { profile: Store.c.profiles[i].key })
            }
        }
    }
}
