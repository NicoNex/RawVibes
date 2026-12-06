pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// Presets: saved grades to apply to any photo.
Icon {
    id: btn
    name: "tag-outline"
    tip: Store.tr("Presets")
    onClicked: pop.open()
    Popup {
        id: pop
        y: btn.height + 4
        x: btn.width - width
        width: 300
        padding: 12
        background: Rectangle { color: Theme.panel; radius: Theme.radiusDialog; border.color: Theme.line }
        ColumnLayout {
            anchors.fill: parent
            spacing: 8
            Heading { text: Store.tr("Presets") }
            Caption {
                visible: (Store.s.presets || []).length === 0
                text: Store.tr("No presets yet. Save the current grade to reuse it on other photos.")
            }
            ListView {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(300, contentHeight)
                clip: true
                WheelScroll {}
                model: (Store.s.presets || []).length
                delegate: ItemDelegate {
                    id: row
                    required property int index
                    readonly property var preset: Store.s.presets[index] || {}
                    width: ListView.view.width
                    // Long names elide before the trash icon instead of running under it.
                    rightPadding: trash.width + spacing
                    text: preset.name || ""
                    onClicked: { Store.cmd("presetApply", { path: row.preset.path }); pop.close() }
                    Icon {
                        id: trash
                        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                        name: "user-trash"; size: 14
                        tip: Store.tr("Remove")
                        onClicked: Store.cmd("presetDelete", { path: row.preset.path })
                    }
                }
            }
            Btn {
                Layout.fillWidth: true
                text: Store.tr("Save Current Grade…")
                highlighted: true
                tip: Store.tr("Save the grade as a preset (Ctrl+S)")
                onClicked: { Store.cmd("presetSave"); pop.close() }
            }
            RowLayout {
                Layout.fillWidth: true
                Btn { Layout.fillWidth: true; flat: true; text: Store.tr("Import…"); onClicked: { Store.cmd("presetImport"); pop.close() } }
                Btn { Layout.fillWidth: true; flat: true; text: Store.tr("Export…"); onClicked: { Store.cmd("presetExport"); pop.close() } }
            }
        }
    }
}
