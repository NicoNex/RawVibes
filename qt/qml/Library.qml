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
    readonly property bool largePicked: large !== null && large.picked
    readonly property bool started: !!s.dir
    readonly property var picked: new Set(s.picked || [])
    function act(a) { Store.cmd("library", { act: a }) }
    function rate(at, n, toggle) { Store.cmd("libraryRate", { at: at, n: n, toggle: toggle }) }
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
                Icon { visible: lib.large !== null; name: "go-previous"; tip: Store.tr("Back to the grid (Esc)"); onClicked: lib.act({ Preview: null }) }
                Btn {
                    visible: lib.large === null
                    text: Store.tr("Open Folder…")
                    flat: true
                    icon.source: "qrc:/icons/folder-open-symbolic.svg"; icon.width: 16; icon.height: 16; icon.color: Theme.text
                    tip: Store.tr("Open another folder (Ctrl+O)")
                    onClicked: Store.cmd("libraryChoose")
                }
                Icon { visible: lib.large === null; name: "go-up"; tip: Store.tr("Folder above (Alt+Up)"); enabled: (lib.s.crumbs || []).length > 1; onClicked: lib.act("Up") }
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
                // The mouse drags a rectangle, not the page: a finger still does.
                acceptedButtons: Qt.NoButton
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
                Keys.onPressed: (e) => {
                    if (e.modifiers & ~Qt.KeypadModifier || e.key < Qt.Key_0 || e.key > Qt.Key_5 || currentIndex < lib.folders.length) return
                    lib.rate(currentIndex - lib.folders.length, e.key - Qt.Key_0, false)
                    e.accepted = true
                }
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
                    function focusIt() { grid.currentIndex = index; grid.forceActiveFocus() }
                    onToggled: (range) => { focusIt(); if (!folder) lib.act(range ? { Range: at } : { Toggle: at }) }
                    onOpened: { focusIt(); grid.open(index) }
                    onRated: (n) => lib.rate(at, n, true)
                    onRested: lib.act({ Hover: at })
                }
            }
            // Dragging over the grid picks the photos in the rectangle, scrolling at its edges.
            Item {
                id: band
                anchors.fill: grid
                visible: grid.visible
                clip: true
                // Where it starts, in the content; where the pointer is, in sight.
                property point from
                readonly property point to: drag.centroid.position
                property string over: ""  // the rows and columns last sent
                readonly property rect box: Qt.rect(Math.min(from.x, to.x), Math.min(from.y, to.y + grid.contentY),
                                                    Math.abs(from.x - to.x), Math.abs(from.y - to.y - grid.contentY))
                function pick() {
                    if (!drag.active) return
                    const col = (x) => Math.max(0, Math.min(grid.cols - 1, Math.floor(x / grid.cellWidth)))
                    const row = (y) => Math.max(0, Math.floor((y - grid.originY) / grid.cellHeight))
                    const [r0, r1, c0, c1] = [row(box.y), row(box.y + box.height), col(box.x), col(box.x + box.width)]
                    const cells = [r0, r1, c0, c1].join()
                    if (cells === over) return
                    over = cells
                    const inside = []
                    for (let r = r0; r <= r1 && r * grid.cols < grid.count; r++)
                        for (let c = c0; c <= c1; c++) {
                            const at = r * grid.cols + c - lib.folders.length
                            if (at >= 0 && at < lib.photos.length) inside.push(at)
                        }
                    lib.act({ Band: inside })
                }
                onBoxChanged: pick()
                DragHandler {
                    id: drag
                    parent: grid  // over the tiles, it would keep their clicks from them
                    target: null
                    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                    onActiveChanged: {
                        if (active) {
                            band.from = Qt.point(centroid.pressPosition.x, centroid.pressPosition.y + grid.contentY)
                            band.over = ""
                            band.pick()
                        } else {
                            lib.act({ Band: null })
                        }
                    }
                }
                FrameAnimation {
                    running: drag.active
                    onTriggered: {
                        const edge = 40, y = band.to.y, clamp = (v) => Math.max(0, Math.min(2 * edge, v))
                        const by = (clamp(y - (grid.height - edge)) - clamp(edge - y)) * 0.4
                        const end = grid.originY + Math.max(0, grid.contentHeight - grid.height)
                        if (by !== 0) grid.contentY = Math.max(grid.originY, Math.min(end, grid.contentY + by))
                    }
                }
                Rectangle {
                    visible: drag.active
                    x: band.box.x; y: band.box.y - grid.contentY; width: band.box.width; height: band.box.height
                    radius: 4
                    color: Qt.alpha(Theme.accent, 0.2)
                    border.color: Theme.accent
                }
            }
            // One photo, large.
            Item {
                anchors.fill: parent
                visible: lib.large !== null
                Image {
                    id: photo
                    anchors { fill: parent; margins: 24; bottomMargin: 92 }
                    source: lib.large === null ? "" : Store.img("large/" + lib.large.id) || Store.img("small/" + lib.large.id)
                    fillMode: Image.PreserveAspectFit
                    cache: false
                    smooth: true
                }
                // Picked, as a tile of the grid is: a frame around it and the tick in its corner.
                Rectangle {
                    visible: photo.status === Image.Ready
                    anchors.centerIn: photo
                    width: photo.paintedWidth + 8; height: photo.paintedHeight + 8
                    color: "transparent"
                    border { color: Theme.accent; width: lib.largePicked ? 4 : 0 }
                    PickCircle {
                        anchors { top: parent.top; right: parent.right; margins: 18 }
                        size: 34
                        picked: lib.largePicked
                        onClicked: lib.act("ToggleShown")
                    }
                }
                Icon { anchors { left: parent.left; verticalCenter: parent.verticalCenter; margins: 16 } name: "go-previous"; tip: Store.tr("Previous photo (Left)"); enabled: !!lib.large && lib.large.at > 0; onClicked: lib.act({ Step: -1 }) }
                Icon { anchors { right: parent.right; verticalCenter: parent.verticalCenter; margins: 16 } name: "go-next"; tip: Store.tr("Next photo (Right)"); enabled: !!lib.large && lib.large.at + 1 < lib.photos.length; onClicked: lib.act({ Step: 1 }) }
                // How it was shot.
                Label {
                    anchors { left: parent.left; right: parent.right; bottom: largeBar.top; margins: 16; bottomMargin: 10 }
                    text: lib.large ? lib.large.shot : ""
                    horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
                    color: Theme.dim; font.pixelSize: Theme.caption
                }
                RowLayout {
                    id: largeBar
                    anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 18 }
                    spacing: 16
                    Btn {
                        text: Store.tr("Grid")
                        icon.source: "qrc:/icons/view-grid-symbolic.svg"; icon.width: 16; icon.height: 16; icon.color: Theme.text
                        tip: Store.tr("Back to the grid (Esc)")
                        onClicked: lib.act({ Preview: null })
                    }
                    Label { text: lib.large ? lib.large.name + "   " + (lib.large.at + 1) + " / " + lib.photos.length : ""; color: Theme.text }
                    Stars { rating: lib.large ? lib.large.rating : 0; focusable: false; onRated: (n) => lib.rate(lib.large.at, n, true) }
                    Btn {
                        readonly property bool on: lib.largePicked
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
