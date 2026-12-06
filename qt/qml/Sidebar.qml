pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import QtQuick.Layouts
import RawVibes

// The tabs (Photo, Grade, Masks, Metadata, LUT Lab), the scopes (pinned on top, or scrolling with the tab) and the tab's controls.
ColumnLayout {
    id: side
    readonly property var s: Store.s
    property bool pinned: true
    signal pinToggled()
    spacing: 0

    TabBar {
        id: tabs
        Layout.fillWidth: true
        readonly property var keys: ["photo", "grade", "masks", "meta", "lab"]
        currentIndex: Math.max(0, keys.indexOf(side.s.tab))
        background: Rectangle { color: Theme.panel; Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Theme.line } }
        Repeater {
            model: [[Store.tr("Photo"), "camera-shutter"], [Store.tr("Grade"), "rawvibes-grade"], [Store.tr("Masks"), "rawvibes-masks"], [Store.tr("Metadata"), "tag-outline"], [Store.tr("LUT Lab"), "rawvibes-lut"]]
            TabButton {
                id: tab
                required property var modelData
                required property int index
                text: modelData[0]
                onClicked: Store.cmd("tab", { tab: tabs.keys[index] })
                icon.source: "qrc:/icons/" + modelData[1] + "-symbolic.svg"
                icon.width: 16; icon.height: 16
                icon.color: checked ? Theme.accent : Theme.dim
                display: AbstractButton.TextUnderIcon
                font.pixelSize: Theme.small
                leftPadding: 0; rightPadding: 0
                ToolTip.visible: hovered; ToolTip.text: modelData[0] + " (Alt+" + (index + 1) + ")"; ToolTip.delay: 800
                contentItem: IconLabel {
                    icon: tab.icon; text: tab.text; display: tab.display; spacing: 2
                    color: tab.checked ? Theme.text : Theme.dim; font: tab.font
                }
                background: Rectangle {
                    color: tab.hovered ? Theme.raised : "transparent"
                    Rectangle { visible: tab.checked; anchors.bottom: parent.bottom; width: parent.width; height: 2; color: Theme.accent }
                }
            }
        }
    }

    ColumnLayout {
        id: pinnedScopes
        Layout.fillWidth: true
        Layout.margins: 12
        Layout.bottomMargin: 0
        visible: side.pinned && side.s.tab !== "lab" && !(side.s.browsing && side.s.tab === "grade")
        RowLayout {
            Layout.fillWidth: true
            Heading { text: Store.tr("Scopes"); Layout.fillWidth: true }
            Icon { name: "view-pin"; tip: Store.tr("Keep scopes in view while scrolling"); checkable: true; checked: side.pinned; onClicked: side.pinToggled() }
        }
        // One Scopes, moved between the pinned and the scrolling place: one kind and height, one frame fetched.
        Scopes { Layout.fillWidth: true; parent: side.pinned ? pinnedScopes : looseScopes }
    }

    // The LUT browser takes the Grade tab's place while it is open.
    LutBrowser {
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.margins: 12
        visible: side.s.browsing === true && side.s.tab === "grade"
    }

    ScrollView {
        id: scroll
        Layout.fillWidth: true
        Layout.fillHeight: true
        visible: !(side.s.browsing === true && side.s.tab === "grade")
        contentWidth: availableWidth
        clip: true
        ColumnLayout {
            // Inset as the pinned scopes, so the scopes do not shift when pinned.
            x: pinnedScopes.Layout.margins
            width: scroll.availableWidth - 2 * x
            spacing: 6
            WheelScroll { flick: scroll.contentItem as Flickable }
            // With the spacing, the pinned scopes' top margin below the tabs.
            Item { Layout.preferredHeight: pinnedScopes.Layout.margins - parent.spacing }
            ColumnLayout {
                id: looseScopes
                Layout.fillWidth: true
                visible: !side.pinned && side.s.tab !== "lab"
                RowLayout {
                    Layout.fillWidth: true
                    Heading { text: Store.tr("Scopes"); Layout.fillWidth: true }
                    Icon { name: "view-pin"; tip: Store.tr("Keep scopes in view while scrolling"); checkable: true; checked: side.pinned; onClicked: side.pinToggled() }
                }
            }
            PhotoPage { Layout.fillWidth: true; visible: side.s.tab === "photo" }
            GradePage { Layout.fillWidth: true; visible: side.s.tab === "grade" }
            MasksPage { Layout.fillWidth: true; visible: side.s.tab === "masks" }
            MetaPage { Layout.fillWidth: true; visible: side.s.tab === "meta" }
            LabPage { Layout.fillWidth: true; visible: side.s.tab === "lab" }
            Btn {
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 6
                Layout.bottomMargin: 18
                visible: side.s.tab === "photo" || side.s.tab === "grade"
                text: Store.tr("Reset all")
                flat: true
                onClicked: Store.cmd("resetAll")
            }
        }
    }
}
