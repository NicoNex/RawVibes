pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// The Grade tab, a grading workflow top to bottom: the look to grade under, balance, primaries,
// secondaries, the look's finishing touches. All of it goes into the exported LUT.
ColumnLayout {
    id: page
    readonly property var s: Store.s
    spacing: 4

    Label { id: lutNote; text: Store.tr("In the exported LUT"); color: Theme.faint; font.pixelSize: Theme.small; Layout.leftMargin: 6 }
    Label {
        Layout.fillWidth: true
        Layout.leftMargin: lutNote.Layout.leftMargin
        textFormat: Text.StyledText
        wrapMode: Text.Wrap
        color: Theme.dim
        font.pixelSize: Theme.caption
        linkColor: Theme.accent
        text: Store.tr("Exported LUT input: <b>{}</b>. <a href=\"photo\">Change in Photo</a>").replace("{}", page.s.profileName || "")
        onLinkActivated: Store.cmd("tab", { tab: "photo" })
    }

    PhaseLabel { text: Store.tr("Look") }
    Section {
        title: Store.tr("LUTs")
        eye: "looks"
        Looks { Layout.fillWidth: true }
    }

    PhaseLabel { text: Store.tr("Balance") }
    Section {
        title: Store.tr("Reference match")
        eye: "g:Match"
        open: false
        MatchPanel { Layout.fillWidth: true }
    }
    GradeTools { Layout.fillWidth: true }
}
