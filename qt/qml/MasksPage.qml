pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// The Masks tab: adjustments to a part of the photo. The shapes to draw, the photo's masks, and
// the selected one's shapes and adjustments.
ColumnLayout {
    id: pg
    readonly property var f: Store.s.masks || ({ list: [], parts: [], brush: {} })
    readonly property var kinds: Store.c.maskKinds || []
    readonly property var concepts: Store.c.maskAi || []
    readonly property bool has: pg.f.selected !== null && pg.f.selected !== undefined
    // The mask pointed at in the list (the next row's enter may come before this one's leave).
    property int over: -1
    onOverChanged: pg.edit({ Peek: pg.over < 0 ? null : pg.over })
    function rename() { nameField.forceActiveFocus() }
    Connections { target: Store; function onRenameMask() { if (pg.visible && pg.has) pg.rename() } }
    function edit(e) { Store.cmd("mask", { edit: e }) }
    spacing: 6

    Section {
        title: Store.tr("Masks")
        RowLayout {
            Layout.fillWidth: true
            spacing: 4
            Repeater {
                model: pg.kinds
                MaskTool {
                    required property var modelData
                    icon.name: modelData.icon
                    text: modelData.name
                    tip: modelData.tip
                    held: pg.f.armedNew === true && pg.f.armed === modelData.key
                    onClicked: pg.edit({ Arm: [modelData.key, "New"] })
                }
            }
        }
        // What AI finds, the most asked for at hand.
        RowLayout {
            Layout.fillWidth: true
            spacing: 4
            Repeater {
                model: pg.concepts.slice(0, Store.c.maskAiMain || 0)
                MaskTool {
                    required property var modelData
                    icon.name: modelData.icon
                    text: modelData.name
                    tip: modelData.tip
                    ai: true
                    onClicked: pg.edit({ Arm: [modelData.key, "New"] })
                }
            }
            MaskTool {
                id: more
                icon.name: "rawvibes-ai"
                text: Store.tr("More")
                ai: true
                tip: Store.tr("More things AI finds in the photo")
                onClicked: concepts.popup(more, 0, more.height)
                Menu {
                    id: concepts
                    Repeater {
                        model: pg.concepts.slice(Store.c.maskAiMain || 0)
                        MenuItem {
                            required property var modelData
                            text: modelData.name
                            icon.source: "qrc:/icons/" + modelData.icon + "-symbolic.svg"; icon.width: 16; icon.height: 16; icon.color: Theme.text
                            AiBadge { anchors { right: parent.right; rightMargin: 10; verticalCenter: parent.verticalCenter } }
                            onTriggered: pg.edit({ Arm: [modelData.key, "New"] })
                        }
                    }
                }
            }
        }
        // What it is up to: a network to download, the download, the search.
        Rectangle {
            id: ai
            readonly property var s: pg.f.ai || null
            visible: s !== null
            Layout.fillWidth: true
            implicitHeight: aiColumn.implicitHeight + 20
            radius: Theme.radius
            color: Theme.raised
            ColumnLayout {
                id: aiColumn
                anchors { left: parent.left; right: parent.right; top: parent.top; margins: 10 }
                spacing: 8
                Label {
                    Layout.fillWidth: true
                    text: ai.s ? ai.s.text : ""
                    wrapMode: Text.Wrap; textFormat: Text.StyledText
                    color: Theme.text; linkColor: Theme.accent; font.pixelSize: Theme.small
                    onLinkActivated: (link) => Qt.openUrlExternally(link)
                }
                ProgressBar { visible: !!ai.s && ai.s.fraction !== null; Layout.fillWidth: true; value: ai.s ? ai.s.fraction || 0 : 0; Accessible.name: Store.tr("Download progress") }
                Btn { visible: !!ai.s && ai.s.missing; Layout.fillWidth: true; highlighted: true; text: Store.tr("Download"); onClicked: Store.cmd("maskModel", { get: true }) }
                Btn { visible: !!ai.s && ai.s.fraction !== null; Layout.fillWidth: true; text: Store.tr("Cancel"); onClicked: Store.cmd("maskModel", { get: false }) }
            }
        }
        Caption {
            readonly property string hint: pg.f.armed === "Linear" ? Store.tr("Drag on the photo from where the mask acts to where it fades out. Shift keeps it straight.")
                : pg.f.armed === "Radial" ? Store.tr("Drag on the photo from the centre out. Shift makes a circle.")
                : pg.f.armed === "Color" ? Store.tr("Click the colour on the photo.")
                : pg.f.list.length === 0 ? Store.tr("Edit only a part of the photo: pick a shape and draw it on the photo.")
                : pg.f.painting && pg.f.brush.follow ? Store.tr("Keep the centre of the brush on what to paint: it stops where the colour changes. Alt erases.")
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
                MaskRow {
                    id: fr
                    required property int index
                    readonly property var e: pg.f.list[index] || ({})
                    icon: e.icon || "rawvibes-masks"
                    label: e.name || ""
                    ai: e.ai === true
                    current: pg.f.selected === index
                    dim: e.on === false
                    onPicked: pg.edit({ Select: index })
                    onRenamed: pg.rename()
                    // Pointing at a mask shows where it acts.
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
            Label { text: Store.tr("Overlay on the photo"); color: Theme.dim; font.pixelSize: Theme.body; elide: Text.ElideRight; Layout.fillWidth: true }
            Repeater {
                model: Store.c.maskTints || []
                AbstractButton {
                    id: swatch
                    required property string modelData
                    required property int index
                    implicitWidth: 24; implicitHeight: 24
                    focusPolicy: Qt.StrongFocus
                    readonly property string tip: [Store.tr("Red overlay"), Store.tr("Green overlay"), Store.tr("Blue overlay"), Store.tr("White overlay")][index]
                    Accessible.name: tip
                    ToolTip.visible: hovered; ToolTip.text: tip; ToolTip.delay: 600
                    onClicked: pg.edit({ Tint: index })
                    background: Rectangle { radius: 12; color: pg.f.tint === swatch.index ? Theme.line : "transparent"; border.color: swatch.visualFocus ? Theme.accent : "transparent" }
                    contentItem: Item { Rectangle { anchors.centerIn: parent; width: 12; height: 12; radius: 6; color: swatch.modelData } }
                }
            }
            Icon {
                name: pg.f.show === false ? "view-conceal" : "view-reveal"
                tip: Store.tr("Show the overlay (O)")
                onClicked: pg.edit({ Show: pg.f.show === false })
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: 8
        visible: pg.has
        TextInput {
            id: nameField
            Layout.fillWidth: true
            text: pg.f.name || ""
            color: Theme.text
            font.pixelSize: Theme.heading; font.weight: Font.DemiBold
            selectByMouse: true
            clip: true
            Accessible.name: Store.tr("Mask name")
            HoverHandler { id: nameHover; cursorShape: Qt.IBeamCursor }
            ToolTip.visible: nameHover.hovered && !activeFocus; ToolTip.text: Store.tr("Click to rename (F2)"); ToolTip.delay: 600
            onAccepted: focus = false
            Keys.onEscapePressed: { text = pg.f.name || ""; focus = false }
            onActiveFocusChanged: {
                // Typed into: no longer the state's, which every change publishes again.
                if (activeFocus) { text = text; return selectAll() }
                if (text.trim() !== pg.f.name) pg.edit({ Rename: text.trim() })
                text = Qt.binding(() => pg.f.name || "")
            }
        }
        Icon { name: "edit-undo"; tip: Store.tr("Reset the adjustments"); onClicked: pg.edit("ResetAdjust") }
    }
    ValueSlider {
        visible: pg.has
        Layout.fillWidth: true
        Layout.leftMargin: 8; Layout.rightMargin: 8
        label: Store.tr("Amount"); from: 0; to: 100; neutral: 100
        value: pg.f.amount ?? 100
        onMoved: (v) => pg.edit({ Amount: v })
    }

    MaskShapes { visible: pg.has; page: pg }

    GradeTools { Layout.fillWidth: true; visible: pg.has; mask: true }

    // RAWs: developed once more for it.
    ColumnLayout {
        Layout.fillWidth: true
        visible: pg.has && Store.s.raw === true
        spacing: 4
        PhaseLabel { text: Store.tr("Detail") }
        Section {
            title: Store.tr("Presence and noise")
            Repeater {
                model: [["clarity", "Clarity", Store.tr("Clarity"), -100], ["sharpness", "Sharpness", Store.tr("Sharpness"), -100], ["dehaze", "Dehaze", Store.tr("Dehaze"), -100],
                        ["noise", "Noise", Store.tr("Luminance noise"), 0], ["color_noise", "ColorNoise", Store.tr("Colour noise"), 0], ["defringe", "Defringe", Store.tr("Defringe"), 0]]
                ValueSlider {
                    id: detail
                    required property var modelData
                    Layout.fillWidth: true
                    label: modelData[2]
                    from: modelData[3]
                    value: pg.f.detail ? pg.f.detail[modelData[0]] : 0
                    onMoved: (v) => pg.edit({ Detail: [detail.modelData[1], v] })
                }
            }
        }
    }
    ColumnLayout {
        Layout.fillWidth: true
        visible: pg.has
        spacing: 4
        PhaseLabel { text: Store.tr("Effects") }
        Section {
            title: Store.tr("Film grain")
            ValueSlider { Layout.fillWidth: true; label: Store.tr("Grain"); from: -100; value: pg.f.grain ?? 0; onMoved: (v) => pg.edit({ Grain: v }) }
        }
    }
}
