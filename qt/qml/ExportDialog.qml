import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import RawVibes

// Export Photo: full resolution of the crop, with every edit; one photo or every one the filmstrip shows.
DialogShell {
    id: dlg
    readonly property var e: Store.s.export || ({})
    readonly property var formats: Store.c.formats || []
    readonly property int fi: Math.max(0, formats.findIndex(f => f.tag === e.format))
    readonly property var fmt: formats[fi] || ({})
    title: Store.tr("Export Photo")
    width: 460
    padding: 20
    visible: e.open === true
    closePolicy: Popup.CloseOnEscape
    onRejected: Store.cmd("exportClosed")
    function settings(format, quality, all) { Store.cmd("exportSettings", { format: format, quality: quality, all: all }) }

    ColumnLayout {
        anchors.fill: parent
        spacing: 12
        Caption { text: Store.tr("Full resolution of the crop, with every edit, in sRGB.") }
        GridLayout {
            Layout.fillWidth: true
            columns: 2
            columnSpacing: 12; rowSpacing: 10
            enabled: dlg.e.busy !== true
            Label { text: Store.tr("Format"); color: Theme.dim }
            Choice {
                Layout.fillWidth: true
                model: Store.c.formatNames
                currentIndex: dlg.fi
                onActivated: (i) => dlg.settings(dlg.formats[i].tag, dlg.e.quality, dlg.e.all)
            }
            Label { text: Store.tr("Quality"); color: Theme.dim; visible: dlg.fmt.lossy === true }
            SpinBox {
                visible: dlg.fmt.lossy === true
                from: 1; to: 100; editable: true
                value: dlg.e.quality || 90
                onValueModified: dlg.settings(dlg.e.format, value, dlg.e.all)
            }
            Label { text: Store.tr("HDR headroom"); color: Theme.dim; visible: dlg.fmt.hdr === true }
            Label { text: dlg.e.headroom || ""; color: Theme.text; visible: dlg.fmt.hdr === true; wrapMode: Text.Wrap; Layout.fillWidth: true }
            Label { text: Store.tr("Size"); color: Theme.dim }
            Label { text: dlg.e.size || ""; color: Theme.text; font.features: { "tnum": 1 } }
            Label { text: Store.tr("File size"); color: Theme.dim }
            Label { text: dlg.e.estimate || "…"; color: Theme.text; font.features: { "tnum": 1 } }
        }
        Switch2 {
            visible: (dlg.e.roll || 0) > 1
            enabled: dlg.e.busy !== true
            title: Store.tr("All photos in the filmstrip")
            subtitle: dlg.e.allSubtitle || ""
            checked: dlg.e.all === true
            onToggled: (on) => dlg.settings(dlg.e.format, dlg.e.quality, on)
        }
        ColumnLayout {
            Layout.fillWidth: true
            visible: dlg.e.busy === true
            Label { text: dlg.e.step || (dlg.e.progress > 0.95 ? Store.tr("Saving…") : Store.tr("Developing…")); color: Theme.dim; font.pixelSize: Theme.small }
            ProgressBar { Layout.fillWidth: true; value: dlg.e.progress || 0 }
        }
        RowLayout {
            Layout.fillWidth: true
            Item { Layout.fillWidth: true }
            Btn { text: Store.tr("Cancel"); flat: true; visible: dlg.e.busy !== true; onClicked: dlg.reject() }
            Btn {
                text: dlg.e.busy === true ? Store.tr("Stop") : Store.tr("Export…")
                highlighted: dlg.e.busy !== true
                onClicked: Store.cmd("exportGo")
            }
        }
    }
}
