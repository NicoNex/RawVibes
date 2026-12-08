pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// A folder's photos, to pick the ones to edit: as a grid, or one at a time.
Rectangle {
    id: lib
    required property var win
    readonly property var s: Store.library
    readonly property var photos: Store.libraryPhotos
    readonly property var folders: s.folders || []
    readonly property var large: s.large || null
    readonly property bool started: !!s.dir
    readonly property var picked: new Set(s.picked || [])
    function act(a) { Store.cmd("library", { act: a }) }
    color: Theme.canvas

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        // The header bar, and the title bar where the window has none of its own.
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: lib.win.lights ? lib.win.lightsBand : 48
            color: Theme.panel
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Theme.line }
            Item {
                anchors.fill: parent
                enabled: lib.win.ownFrame || lib.win.mac
                DragHandler { target: null; onActiveChanged: if (active) lib.win.startSystemMove() }
                TapHandler { onDoubleTapped: lib.win.toggleMaximized() }
            }
            RowLayout {
                anchors { fill: parent; leftMargin: lib.win.lights ? lib.win.lightsInset + 16 : 8; rightMargin: lib.win.lights ? lib.win.lightsEdge : 8 }
                spacing: 4
                Btn {
                    text: Store.tr("Open Folder…")
                    flat: true
                    icon.source: "qrc:/icons/folder-open-symbolic.svg"; icon.width: 16; icon.height: 16; icon.color: Theme.text
                    tip: Store.tr("Open another folder (Ctrl+O)")
                    onClicked: Store.cmd("libraryChoose")
                }
                Icon { name: "go-up"; tip: Store.tr("Folder above (Alt+Up)"); enabled: (lib.s.crumbs || []).length > 1; onClicked: lib.act("Up") }
                Item { Layout.fillWidth: true }
                // The way down to this folder: the last few, as the bar has no room for more.
                Repeater {
                    model: (lib.s.crumbs || []).slice(-4)
                    RowLayout {
                        id: crumb
                        required property var modelData
                        required property int index
                        spacing: 2
                        Label { visible: crumb.index > 0; text: "/"; color: Theme.faint }
                        Btn {
                            flat: true
                            text: crumb.modelData.name.length > 24 ? crumb.modelData.name.slice(0, 23) + "…" : crumb.modelData.name
                            font.weight: crumb.modelData.path === lib.s.dir ? Font.DemiBold : Font.Normal
                            leftPadding: 6; rightPadding: 6
                            implicitWidth: implicitContentWidth + leftPadding + rightPadding
                            tip: crumb.modelData.path
                            onClicked: lib.act({ Open: crumb.modelData.path })
                        }
                    }
                }
                Item { Layout.fillWidth: true }
                Btn {
                    text: lib.s.editLabel || ""
                    highlighted: true
                    enabled: (lib.s.chosen || 0) > 0
                    tip: Store.tr("Edit the selected photos (Ctrl+Enter)")
                    onClicked: Store.cmd("libraryEdit")
                }
                WindowButtons { win: lib.win }
            }
        }
        RowLayout {
            visible: lib.started && lib.large === null
            Layout.fillWidth: true
            Layout.margins: 8
            spacing: 8
            Choice {
                Layout.preferredWidth: 160
                model: (Store.c.libraryKinds || []).map(k => k.name)
                currentIndex: (Store.c.libraryKinds || []).findIndex(k => k.key === (lib.s.order || {}).kind)
                Accessible.name: Store.tr("Show")
                onActivated: (i) => lib.act({ Kind: Store.c.libraryKinds[i].key })
            }
            Choice {
                Layout.preferredWidth: 160
                model: (Store.c.librarySorts || []).map(k => k.name)
                currentIndex: (Store.c.librarySorts || []).findIndex(k => k.key === (lib.s.order || {}).sort)
                Accessible.name: Store.tr("Sort by")
                onActivated: (i) => lib.act({ Sort: Store.c.librarySorts[i].key })
            }
            Icon {
                readonly property bool desc: !!lib.s.order && lib.s.order.descending
                name: desc ? "view-sort-descending" : "view-sort-ascending"
                tip: desc ? Store.tr("Descending") : Store.tr("Ascending")
                onClicked: lib.act({ Descending: !desc })
            }
            Item { Layout.fillWidth: true }
            Label { text: lib.s.count || ""; color: Theme.dim }
            Btn { flat: true; text: Store.tr("Select all"); tip: Store.tr("Select all the photos shown (Ctrl+A)"); onClicked: lib.act("All") }
            Btn { flat: true; visible: (lib.s.selected || 0) > 0; text: Store.tr("Select none"); onClicked: lib.act("Clear") }
        }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            // Which folder?
            ColumnLayout {
                visible: !lib.started
                anchors.centerIn: parent
                spacing: 12
                Label { Layout.alignment: Qt.AlignHCenter; text: Store.tr("Which folder?"); color: Theme.text; font.pixelSize: 22; font.weight: Font.Bold }
                Label { Layout.alignment: Qt.AlignHCenter; text: Store.tr("Choose a folder, then the photos in it to edit."); color: Theme.dim }
                Btn { Layout.alignment: Qt.AlignHCenter; highlighted: true; text: Store.tr("Open Folder…"); onClicked: Store.cmd("libraryChoose") }
                Btn { Layout.alignment: Qt.AlignHCenter; visible: !!lib.s.last; text: lib.s.last ? lib.s.last.label : ""; onClicked: lib.act({ Open: lib.s.last.path }) }
                Btn { Layout.alignment: Qt.AlignHCenter; visible: !!lib.s.session; text: lib.s.session || ""; onClicked: Store.cmd("librarySession") }
            }
            BusyIndicator { anchors.centerIn: parent; running: visible; visible: lib.s.loading === true && grid.count === 0 }
            Label {
                anchors.centerIn: parent
                visible: lib.started && !lib.s.loading && grid.count === 0
                text: lib.s.error ? Store.tr("Cannot read this folder") + "\n" + lib.s.error : Store.tr("No photos here")
                horizontalAlignment: Text.AlignHCenter
                color: Theme.dim; font.pixelSize: Theme.title
            }
            GridView {
                id: grid
                anchors { fill: parent; leftMargin: 8; rightMargin: 8 }
                visible: lib.started && lib.large === null  // even empty, it would take the clicks meant for what is under it
                focus: visible
                clip: true
                WheelScroll { flick: grid }
                readonly property int cols: Math.max(1, Math.floor(width / 232))
                cellWidth: width / cols
                cellHeight: cellWidth * 0.68 + 48
                boundsBehavior: Flickable.StopAtBounds
                model: lib.started ? lib.folders.length + lib.photos.length : 0
                ScrollBar.vertical: ScrollBar {}
                Accessible.name: Store.tr("Photos")
                // What is in sight, a row more on either side, for only that to be read.
                readonly property int first: Math.max(0, (Math.floor((contentY - originY) / cellHeight) - 1) * cols - lib.folders.length)
                readonly property int last: Math.max(0, (Math.ceil((contentY - originY + height) / cellHeight) + 1) * cols - lib.folders.length)
                readonly property string seen: first + " " + last
                onSeenChanged: Store.cmd("librarySeen", { from: first, to: last })
                function open(i) {
                    if (i < lib.folders.length) lib.act({ Open: lib.folders[i].path })
                    else lib.act({ Preview: i - lib.folders.length })
                }
                Keys.onReturnPressed: (e) => { if (e.modifiers & Qt.ControlModifier) e.accepted = false; else if (currentIndex >= 0) open(currentIndex) }
                Keys.onSpacePressed: if (currentIndex >= lib.folders.length) lib.act({ Toggle: currentIndex - lib.folders.length })
                // The photo last seen large, or in the editor.
                readonly property int reveal: lib.s.reveal ? lib.s.reveal[1] : 0
                onRevealChanged: Qt.callLater(() => {
                    if (!lib.s.reveal || reveal === 0) return
                    currentIndex = lib.folders.length + lib.s.reveal[0]
                    positionViewAtIndex(currentIndex, GridView.Contain)
                })
                delegate: LibraryTile {
                    id: cell
                    required property int index
                    readonly property int at: index - lib.folders.length
                    width: grid.cellWidth; height: grid.cellHeight
                    folder: at < 0
                    entry: (folder ? lib.folders[index] : lib.photos[at]) || ({})
                    picked: !folder && lib.picked.has(at)
                    current: grid.activeFocus && grid.currentIndex === index
                    onClicked: (shift) => {
                        grid.currentIndex = index
                        grid.forceActiveFocus()
                        if (folder) grid.open(index)
                        else lib.act(shift ? { Range: at } : { Toggle: at })
                    }
                    onOpened: if (!folder) grid.open(index)
                }
            }
            // One photo, large.
            Item {
                anchors.fill: parent
                visible: lib.large !== null
                Image {
                    anchors { fill: parent; margins: 24; bottomMargin: 72 }
                    source: lib.large === null ? "" : Store.img("large/" + lib.large.id) || Store.img("small/" + lib.large.id)
                    fillMode: Image.PreserveAspectFit
                    cache: false
                    smooth: true
                }
                Icon { anchors { left: parent.left; verticalCenter: parent.verticalCenter; margins: 16 } name: "go-previous"; tip: Store.tr("Previous photo (Left)"); enabled: !!lib.large && lib.large.at > 0; onClicked: lib.act({ Step: -1 }) }
                Icon { anchors { right: parent.right; verticalCenter: parent.verticalCenter; margins: 16 } name: "go-next"; tip: Store.tr("Next photo (Right)"); enabled: !!lib.large && lib.large.at + 1 < lib.photos.length; onClicked: lib.act({ Step: 1 }) }
                RowLayout {
                    anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 18 }
                    spacing: 16
                    Btn {
                        text: Store.tr("Grid")
                        icon.source: "qrc:/icons/view-grid-symbolic.svg"; icon.width: 16; icon.height: 16; icon.color: Theme.text
                        tip: Store.tr("Back to the grid (Esc)")
                        onClicked: lib.act({ Preview: null })
                    }
                    Label { text: lib.large ? lib.large.name + "   " + (lib.large.at + 1) + " / " + lib.photos.length : ""; color: Theme.text }
                    Label { visible: text !== ""; text: lib.large ? "★".repeat(lib.large.rating) : ""; color: Theme.accent }
                    Btn {
                        readonly property bool on: !!lib.large && lib.large.picked
                        highlighted: on
                        text: on ? Store.tr("Selected") : Store.tr("Select")
                        icon.source: "qrc:/icons/" + (on ? "object-select" : "list-add") + "-symbolic.svg"; icon.width: 16; icon.height: 16; icon.color: on ? Theme.accentInk : Theme.text
                        tip: Store.tr("Select this photo (Space)")
                        onClicked: lib.act("ToggleShown")
                    }
                }
            }
        }
    }
}
