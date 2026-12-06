pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import QtQuick.Layouts
import RawVibes

// The Filters tab: adjustments to a part of the photo. The shapes to draw, the photo's filters, and
// the selected one's mask and adjustments.
ColumnLayout {
    id: pg
    readonly property var f: Store.s.filters || ({ list: [], parts: [], brush: {} })
    readonly property var kinds: Store.c.filterKinds || []
    readonly property bool has: pg.f.selected !== null && pg.f.selected !== undefined
    // The filter pointed at in the list (the next row's enter may come before this one's leave).
    property int over: -1
    onOverChanged: pg.edit({ Peek: pg.over < 0 ? null : pg.over })
    function edit(e) { Store.cmd("filter", { edit: e }) }
    spacing: 6

    Section {
        title: Store.tr("Filters")
        RowLayout {
            Layout.fillWidth: true
            spacing: 4
            Repeater {
                model: pg.kinds
                AbstractButton {
                    id: tool
                    required property var modelData
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    implicitHeight: 54
                    hoverEnabled: true
                    focusPolicy: Qt.StrongFocus
                    Accessible.name: modelData.tip
                    ToolTip.visible: hovered; ToolTip.text: modelData.tip; ToolTip.delay: 600
                    readonly property bool held: pg.f.armedNew === true && pg.f.armed === modelData.key
                    onClicked: pg.edit({ Arm: [modelData.key, "New"] })
                    contentItem: IconLabel {
                        icon.source: "qrc:/icons/" + tool.modelData.icon + "-symbolic.svg"
                        icon.width: 16; icon.height: 16
                        icon.color: tool.held ? Theme.accentInk : Theme.text
                        text: tool.modelData.name; display: AbstractButton.TextUnderIcon; spacing: 4
                        color: tool.held ? Theme.accentInk : Theme.text
                        font.pixelSize: Theme.small
                    }
                    background: Rectangle {
                        radius: Theme.radius
                        color: tool.held ? Theme.accent : (tool.down || tool.hovered ? Theme.line : Theme.raised)
                        border.color: tool.visualFocus ? Theme.accent : "transparent"
                    }
                }
            }
        }
        Caption {
            readonly property string hint: pg.f.armed === "Linear" ? Store.tr("Drag on the photo from where the filter acts to where it fades out. Shift keeps it straight.")
                : pg.f.armed === "Radial" ? Store.tr("Drag on the photo from the centre out. Shift makes a circle.")
                : pg.f.armed === "Color" ? Store.tr("Click the colour on the photo.")
                : pg.f.list.length === 0 ? Store.tr("Edit only a part of the photo: pick a shape and draw it on the photo.")
                : pg.f.painting ? Store.tr("Paint on the photo. Alt erases, [ and ] change the size, Ctrl+wheel too.") : ""
            text: hint
            visible: hint !== ""
        }
        // By count, so a row is never rebuilt under the pointer.
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 1
            Repeater {
                model: pg.f.list.length
                onItemRemoved: pg.over = -1
                FilterRow {
                    id: fr
                    required property int index
                    readonly property var e: pg.f.list[index] || ({})
                    icon: e.icon || "rawvibes-filters"
                    label: e.name || ""
                    current: pg.f.selected === index
                    dim: e.on === false
                    onPicked: pg.edit({ Select: index })
                    // Pointing at a filter shows where it acts.
                    onHoveredChanged: if (hovered) pg.over = index; else if (pg.over === index) pg.over = -1
                    Icon { opacity: fr.hovered || activeFocus ? 1 : 0; name: "edit-copy"; tip: Store.tr("Duplicate"); onClicked: pg.edit({ Duplicate: fr.index }) }
                    Icon { opacity: fr.hovered || activeFocus ? 1 : 0; name: "user-trash"; tip: Store.tr("Delete (Del)"); onClicked: pg.edit({ Delete: fr.index }) }
                    Icon {
                        name: fr.e.on === false ? "view-conceal" : "view-reveal"
                        tip: fr.e.on === false ? Store.tr("Switch on") : Store.tr("Switch off")
                        onClicked: pg.edit({ On: [fr.index, fr.e.on === false] })
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 2
            Label { text: Store.tr("Mask on the photo"); color: Theme.dim; font.pixelSize: Theme.body; elide: Text.ElideRight; Layout.fillWidth: true }
            Repeater {
                model: Store.c.filterTints || []
                AbstractButton {
                    id: swatch
                    required property string modelData
                    required property int index
                    implicitWidth: 24; implicitHeight: 24
                    focusPolicy: Qt.StrongFocus
                    readonly property string tip: [Store.tr("Red mask"), Store.tr("Green mask"), Store.tr("Blue mask"), Store.tr("White mask")][index]
                    Accessible.name: tip
                    ToolTip.visible: hovered; ToolTip.text: tip; ToolTip.delay: 600
                    onClicked: pg.edit({ Tint: index })
                    background: Rectangle { radius: 12; color: pg.f.tint === swatch.index ? Theme.line : "transparent"; border.color: swatch.visualFocus ? Theme.accent : "transparent" }
                    contentItem: Item { Rectangle { anchors.centerIn: parent; width: 12; height: 12; radius: 6; color: swatch.modelData } }
                }
            }
            Icon {
                name: pg.f.show === false ? "view-conceal" : "view-reveal"
                tip: Store.tr("Show the mask (O)")
                onClicked: pg.edit({ Show: pg.f.show === false })
            }
        }
    }

    TextInput {
        id: nameField
        visible: pg.has
        Layout.fillWidth: true
        Layout.leftMargin: 8
        text: pg.f.name || ""
        color: Theme.text
        font.pixelSize: Theme.heading; font.weight: Font.DemiBold
        selectByMouse: true
        clip: true
        Accessible.name: Store.tr("Filter name")
        HoverHandler { id: nameHover; cursorShape: Qt.IBeamCursor }
        ToolTip.visible: nameHover.hovered && !activeFocus; ToolTip.text: Store.tr("Click to rename"); ToolTip.delay: 600
        onAccepted: focus = false
        Keys.onEscapePressed: { text = pg.f.name || ""; focus = false }
        onActiveFocusChanged: {
            // Typed into: no longer the state's, which every change publishes again.
            if (activeFocus) { text = text; return selectAll() }
            if (text.trim() !== pg.f.name) pg.edit({ Rename: text.trim() })
            text = Qt.binding(() => pg.f.name || "")
        }
    }

    FilterMask { visible: pg.has; page: pg }

    Section {
        visible: pg.has
        title: Store.tr("Adjustments")
        header: Icon { name: "edit-undo"; tip: Store.tr("Reset the adjustments"); onClicked: pg.edit("ResetAdjust") }
        ValueSlider { Layout.fillWidth: true; label: Store.tr("Amount"); from: 0; to: 100; neutral: 100; value: pg.f.amount ?? 100; onMoved: (v) => pg.edit({ Amount: v }) }
        component Adjust: ValueSlider {
            property int i
            readonly property real r: (Store.c.filterRanges || [])[i] || 100
            Layout.fillWidth: true
            from: -r; to: r
            decimals: r < 10 ? 2 : 0
            value: pg.f.adjust ? pg.f.adjust[i] : 0
            onMoved: (v) => pg.edit({ Adjust: [i, v] })
        }
        PhaseLabel { text: Store.tr("Light") }
        Adjust { i: 2; label: Store.tr("Exposure") }
        Adjust { i: 3; label: Store.tr("Contrast") }
        Adjust { i: 4; label: Store.tr("Highlights") }
        Adjust { i: 5; label: Store.tr("Shadows") }
        Adjust { i: 6; label: Store.tr("Whites") }
        Adjust { i: 7; label: Store.tr("Blacks") }
        PhaseLabel { text: Store.tr("Colour") }
        Adjust { i: 0; label: Store.tr("Temperature"); track: Theme.temperatureTrack }
        Adjust { i: 1; label: Store.tr("Tint"); track: Theme.tintTrack }
        Adjust { i: 8; label: Store.tr("Saturation") }
        Adjust { i: 9; label: Store.tr("Vibrance") }
        Adjust { i: 10; label: Store.tr("Hue") }
    }
}
