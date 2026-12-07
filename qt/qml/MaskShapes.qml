pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// The selected mask's shapes, how they combine, and the selected shape's controls.
Section {
    id: mask
    // The Masks tab.
    required property var page
    title: Store.tr("Shapes")
    ColumnLayout {
        Layout.fillWidth: true
        spacing: 1
        Repeater {
            model: mask.page.f.parts.length
            MaskRow {
                id: pr
                required property int index
                readonly property var e: mask.page.f.parts[index] || ({})
                icon: e.icon || "rawvibes-masks"
                label: e.name || ""
                ai: e.ai === true
                current: mask.page.f.part === index
                onPicked: mask.page.edit({ Part: index })
                // The first shape starts the mask; each after it says how it combines, and can go.
                before: Icon {
                    visible: pr.index > 0
                    name: pr.e.modeIcon || "list-add"
                    tip: Store.tr("{}: click to change").replace("{}", pr.e.modeName || "")
                    onClicked: mask.page.edit({ PartMode: [pr.index, pr.e.modeNext] })
                }
                Icon { name: "rawvibes-invert"; tip: Store.tr("Invert"); checkable: true; checked: pr.e.invert === true; onClicked: mask.page.edit({ PartInvert: [pr.index, !pr.e.invert] }) }
                Icon { visible: mask.page.f.parts.length > 1; name: "user-trash"; tip: Store.tr("Remove from the mask"); onClicked: mask.page.edit({ PartRemove: pr.index }) }
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: 2
        Repeater {
            model: Store.c.maskModes || []
            Btn {
                id: combine
                required property var modelData
                required property int index
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                text: modelData.name
                font.pixelSize: Theme.small
                leftPadding: 4; rightPadding: 4; spacing: 4
                icon.source: "qrc:/icons/" + modelData.icon + "-symbolic.svg"
                icon.width: 12; icon.height: 12; icon.color: Theme.text
                tip: [Store.tr("Add a shape to the mask"), Store.tr("Take a shape out of the mask"), Store.tr("Keep only the mask inside a shape")][index]
                onClicked: shapes.popup(combine, 0, combine.height)
                Menu {
                    id: shapes
                    height: Math.min(implicitHeight, 440)
                    Repeater {
                        model: mask.page.kinds.concat(mask.page.concepts)
                        MenuItem {
                            id: shape
                            required property var modelData
                            text: modelData.name
                            icon.source: "qrc:/icons/" + modelData.icon + "-symbolic.svg"; icon.width: 16; icon.height: 16; icon.color: Theme.text
                            AiBadge { visible: shape.modelData.ai; anchors { right: parent.right; rightMargin: 10; verticalCenter: parent.verticalCenter } }
                            onTriggered: mask.page.edit({ Arm: [modelData.key, { Part: combine.modelData.key }] })
                        }
                    }
                }
            }
        }
    }
    Btn {
        visible: mask.page.f.kind === "Color"
        Layout.fillWidth: true
        text: Store.tr("Pick another colour")
        icon.source: "qrc:/icons/color-select-symbolic.svg"; icon.width: 16; icon.height: 16; icon.color: mask.page.f.armedPick ? Theme.accentInk : Theme.text
        highlighted: mask.page.f.armedPick === true
        onClicked: mask.page.edit({ Arm: ["Color", "Replace"] })
    }
    ColumnLayout {
        visible: mask.page.f.kind === "Brush"
        Layout.fillWidth: true
        spacing: 6
        Toggles {
            Layout.fillWidth: true
            model: [Store.tr("Paint"), Store.tr("Erase")]
            current: mask.page.f.brush.erase ? 1 : 0
            onPicked: (i) => mask.page.edit({ Erase: i === 1 })
        }
        ValueSlider { Layout.fillWidth: true; label: Store.tr("Size"); from: 5; to: 100; neutral: Store.c.brushSize; value: mask.page.f.brush.size ?? 5; onMoved: (v) => mask.page.edit({ Brush: ["Size", v] }) }
        ValueSlider { Layout.fillWidth: true; label: Store.tr("Feather"); from: 0; to: 100; neutral: 60; value: mask.page.f.brush.feather ?? 0; onMoved: (v) => mask.page.edit({ Brush: ["Feather", v] }) }
        ValueSlider { Layout.fillWidth: true; label: Store.tr("Flow"); from: 1; to: 100; neutral: 100; value: mask.page.f.brush.flow ?? 1; onMoved: (v) => mask.page.edit({ Brush: ["Flow", v] }) }
        Switch2 {
            title: Store.tr("Follow edges")
            checked: mask.page.f.brush.follow === true
            onToggled: (on) => mask.page.edit({ Follow: on })
            HoverHandler { id: followHover }
            ToolTip.visible: followHover.hovered; ToolTip.text: Store.tr("Paint only what is like the colour under the centre of the brush (A)"); ToolTip.delay: 600
        }
        ValueSlider { visible: mask.page.f.brush.follow === true; Layout.fillWidth: true; label: Store.tr("Edge sensitivity"); from: 1; to: 100; neutral: 50; value: mask.page.f.brush.edges ?? 50; onMoved: (v) => mask.page.edit({ Brush: ["Edges", v] }) }
        Btn { Layout.alignment: Qt.AlignHCenter; flat: true; text: Store.tr("Clear strokes"); onClicked: mask.page.edit("ClearBrush") }
    }
    Repeater {
        model: [["grow", "Grow", Store.tr("Expand or contract"), 0, -100], ["soft", "Soft", Store.tr("Feather"), 0], ["low", "Low", Store.tr("Darkest tone"), 60], ["high", "High", Store.tr("Brightest tone"), 100], ["range", "Range", Store.tr("Range"), 25],
                ["feather", "Feather", Store.tr("Feather"), 50], ["opacity", "Opacity", Store.tr("Opacity"), 100]]
        ValueSlider {
            required property var modelData
            readonly property var v: mask.page.f[modelData[0]]
            visible: v !== null && v !== undefined
            Layout.fillWidth: true
            label: modelData[2]; from: modelData[4] ?? 0; to: 100; neutral: modelData[3]
            value: v ?? 0
            onMoved: (v) => mask.page.edit({ Field: [modelData[1], v] })
        }
    }
}
