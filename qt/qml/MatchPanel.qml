import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import RawVibes

// Reference match: tones and colours of a reference (a film still, a photo you love, the camera's JPEG) onto this photo.
StackLayout {
    id: mpanel
    readonly property var s: Store.s
    currentIndex: mpanel.s.matching === "busy" ? 1 : (mpanel.s.matching === "set" ? 2 : 0)
    ColumnLayout {
        spacing: 10
        Caption { text: Store.tr("Make this photo look like a reference: a film still, a photo you love. Tones and colours are matched; refine the rest with the other tools.") }
        Btn { Layout.alignment: Qt.AlignHCenter; text: Store.tr("Choose Reference…"); onClicked: Store.cmd("matchChoose") }
        Btn {
            Layout.alignment: Qt.AlignHCenter
            visible: mpanel.s.raw === true
            flat: true
            text: Store.tr("Camera JPEG")
            tip: Store.tr("As in camera: match the JPEG the camera embedded in the RAW")
            onClicked: Store.cmd("matchCamera")
        }
    }
    BusyIndicator { running: mpanel.s.matching === "busy"; Layout.alignment: Qt.AlignHCenter }
    ColumnLayout {
        spacing: 6
        Image {
            Layout.fillWidth: true
            Layout.preferredHeight: 110
            visible: Store.gen("match") > 0 && (mpanel.s.matchFile || mpanel.s.matchName !== "")
            source: Store.img("match")
            fillMode: Image.PreserveAspectCrop
            cache: false
            clip: true
            Accessible.name: Store.tr("Reference photo")
        }
        Label { text: mpanel.s.matchName || ""; color: Theme.dim; font.pixelSize: Theme.small; elide: Text.ElideMiddle; Layout.fillWidth: true }
        ValueSlider {
            Layout.fillWidth: true
            label: Store.tr("Strength"); from: 0; to: 100; neutral: 100
            value: mpanel.s.matchAmount || 0
            onMoved: (v) => Store.cmd("matchAmount", { v: v })
        }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            Btn { flat: true; text: Store.tr("Change…"); onClicked: Store.cmd("matchChoose") }
            Btn { flat: true; text: Store.tr("Remove"); onClicked: Store.cmd("matchClear") }
        }
    }
}
