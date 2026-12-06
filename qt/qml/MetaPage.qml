pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// The Metadata tab: what the camera recorded (read only) and the photo's own title, keywords, rights and location.
ColumnLayout {
    id: mp
    readonly property var s: Store.s
    readonly property var m: mp.s.meta || ({})
    readonly property var cam: mp.s.camera || ["—", "—", "—", "—", "—"]
    enabled: mp.s.hasPhoto === true
    spacing: 10

    component Field: ColumnLayout {
        id: field
        property string key
        property string title
        Layout.fillWidth: true
        spacing: 2
        Label { text: field.title; color: Theme.dim; font.pixelSize: Theme.small }
        TextField {
            Layout.fillWidth: true
            text: mp.m[field.key] || ""
            Accessible.name: field.title
            // Each keystroke, not on focus out: a click on the filmstrip or closing the window keeps it.
            onTextEdited: Store.cmd("meta", { field: field.key, text: text })
        }
    }
    component Fact: ColumnLayout {
        id: fact
        property string title
        property string value
        Layout.fillWidth: true
        spacing: 1
        Label { text: fact.title; color: Theme.dim; font.pixelSize: Theme.small }
        Label { text: fact.value; color: Theme.text; font.pixelSize: Theme.body; wrapMode: Text.Wrap; Layout.fillWidth: true }
    }
    component Group: Heading { Layout.topMargin: 6 }

    // The shot card.
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: card.implicitHeight + 2 * card.anchors.margins
        radius: Theme.radiusLarge
        gradient: Gradient {
            orientation: Gradient.Vertical
            GradientStop { position: 0; color: Qt.rgba(0.88, 0.63, 0.25, 0.16) }
            GradientStop { position: 1; color: Theme.raised }
        }
        GridLayout {
            id: card
            anchors { fill: parent; margins: 12 }
            columns: 2
            columnSpacing: 12; rowSpacing: 8
            Fact { Layout.columnSpan: 2; title: Store.tr("Shot"); value: mp.cam[0] }
            Fact { title: Store.tr("Exposure"); value: mp.cam[1] }
            Fact { title: Store.tr("Focal length"); value: mp.cam[2] }
            Fact { title: Store.tr("Taken"); value: mp.cam[3] }
            Fact { title: Store.tr("GPS location"); value: mp.cam[4] }
        }
    }

    Group { text: Store.tr("Description") }
    Field { key: "title"; title: Store.tr("Title") }
    Field { key: "caption"; title: Store.tr("Caption") }

    Group { text: Store.tr("Keywords") }
    Flow {
        Layout.fillWidth: true
        spacing: 6
        Repeater {
            model: (mp.m.keywords || []).length
            Btn {
                id: chip
                required property int index
                readonly property string word: mp.m.keywords[index]
                text: word + "  ✕"
                flat: true
                tip: Store.tr("Remove “{}”").replace("{}", word)
                onClicked: Store.cmd("meta", { field: "keywords", text: mp.m.keywords.filter(w => w !== word).join(", ") })
                background: Rectangle { radius: height / 2; color: chip.hovered ? Theme.line : Theme.raised }
            }
        }
    }
    TextField {
        Layout.fillWidth: true
        placeholderText: Store.tr("Add keywords…")
        onAccepted: {
            Store.cmd("meta", { field: "keywords", text: (mp.m.keywords || []).concat([text]).join(", ") })
            text = ""
        }
    }

    Group { text: Store.tr("Rights") }
    Field {
        key: "creator"
        title: mp.m.creatorDefault ? Store.tr("{} (empty: {})").replace("{}", Store.tr("Creator")).replace("{}", mp.m.creatorDefault) : Store.tr("Creator")
    }
    Field {
        key: "copyright"
        title: mp.m.copyrightDefault ? Store.tr("{} (empty: {})").replace("{}", Store.tr("Copyright")).replace("{}", mp.m.copyrightDefault) : Store.tr("Copyright")
    }

    Group { text: Store.tr("Location") }
    Field { key: "city"; title: Store.tr("City") }
    Field { key: "country"; title: Store.tr("Country") }

    Label {
        Layout.fillWidth: true
        Layout.topMargin: 6
        textFormat: Text.StyledText
        wrapMode: Text.Wrap
        color: Theme.dim; font.pixelSize: Theme.caption
        linkColor: Theme.accent
        text: mp.s.policyNote
        onLinkActivated: Store.prefsRequested()
    }
}
