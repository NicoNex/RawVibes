pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Shapes
import RawVibes
import RawVibes.Hdr

// The photo as graded, and everything done on it: zoom and pan, the before/after split,
// the white-balance picker, the crop frame and the level line.
Rectangle {
    id: photoCanvas
    readonly property var s: Store.s
    readonly property int margin: 24
    readonly property real dpr: Screen.devicePixelRatio
    color: photoCanvas.s.prefs && photoCanvas.s.prefs.background === "black" ? "#000000"
         : photoCanvas.s.prefs && photoCanvas.s.prefs.background === "white" ? "#f4f4f4" : Theme.canvas
    clip: true

    // The picture area in device pixels: what the GPU renders the view to.
    function report() {
        Store.cmd("canvasSize", { w: Math.max(1, (width - 2 * margin) * dpr), h: Math.max(1, (height - 2 * margin) * dpr) })
    }
    onWidthChanged: resize.restart()
    onHeightChanged: resize.restart()
    onDprChanged: resize.restart()  // a Retina and a non-Retina screen: same size, other pixels
    Component.onCompleted: report()
    Timer { id: resize; interval: 60; onTriggered: photoCanvas.report() }

    function area(x, y) { return { x: (x - margin) * dpr, y: (y - margin) * dpr } }

    Image {
        id: photo
        anchors { fill: parent; margins: photoCanvas.margin }
        source: Store.img("photo")
        // Hidden only under an HDR window that shows HDR: while it checks its swapchain, the photo stays,
        // and where the window leaves the bars on the photo free.
        visible: photoCanvas.s.canvas === "image" && !(hdrView.visible && hdr.hdr && !hdrView.cut)
        fillMode: Image.PreserveAspectFit
        cache: false
        smooth: true
        asynchronous: false
        // Keeps the last frame on screen while the next one is decoded: no flash between frames.
        retainWhileLoading: true
    }

    // Where the photo is drawn inside `photo`, for the overlays.
    readonly property rect shown: Qt.rect(photo.x + (photo.width - photo.paintedWidth) / 2,
                                          photo.y + (photo.height - photo.paintedHeight) / 2,
                                          photo.paintedWidth, photo.paintedHeight)
    // Where the HDR window goes: `shown`, but a change under a pixel is ignored. A draft frame's aspect
    // differs from the full one's by a rounding, and each resize of a native window flashes on macOS.
    property rect place
    function settle() {
        const s = shown, p = place
        if (Math.abs(s.x - p.x) >= 1 || Math.abs(s.y - p.y) >= 1 || Math.abs(s.width - p.width) >= 1 || Math.abs(s.height - p.height) >= 1)
            place = s
    }
    onShownChanged: settle()

    // Before | after: the ungraded side is on the left of the line.
    Rectangle {
        visible: photoCanvas.s.compare && photoCanvas.s.canvas === "image"
        x: photoCanvas.shown.x + photoCanvas.s.split * photoCanvas.shown.width - width / 2
        y: photoCanvas.shown.y; width: 2; height: photoCanvas.shown.height
        color: Theme.text
        opacity: 0.9
        Rectangle {
            anchors.centerIn: parent
            width: 22; height: 22; radius: width / 2
            color: Theme.panel; border.color: Theme.text
            Text { anchors.centerIn: parent; text: "⇔"; color: Theme.text; font.pixelSize: 12 }
        }
    }

    Column {
        anchors.centerIn: parent
        spacing: 12
        visible: photoCanvas.s.canvas !== "image"
        BusyIndicator { anchors.horizontalCenter: parent.horizontalCenter; running: photoCanvas.s.canvas === "loading"; visible: running }
        Label {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: photoCanvas.s.canvas === "empty"
            text: Store.tr("Open a photo")
            color: Theme.text; font.pixelSize: 20; font.weight: Font.DemiBold
        }
        Label {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: photoCanvas.s.canvas === "empty"
            text: Store.tr("Drop camera RAWs, JPEGs, TIFFs or PNGs here, or choose files. Open several to edit them together.\nEvery grade can also be exported as a .cube LUT.")
            color: Theme.dim
            horizontalAlignment: Text.AlignHCenter
        }
        Btn {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: photoCanvas.s.canvas === "empty"
            text: Store.tr("Open Photo…")
            onClicked: Store.cmd("open")
        }
    }

    CanvasPointer { id: pointer; anchors.fill: parent; canvas: photoCanvas }
    FilterOverlay { anchors.fill: parent; canvas: photoCanvas; pointer: pointer }

    // The HDR rendition on an HDR surface laid exactly over the photo; the SDR photo stays under it.
    // A native window sits above every Qt Quick item, so it steps aside while anything is drawn on the photo.
    HdrWindow {
        id: hdr
        color: "black"
        onHdrChanged: {
            probe.running = false
            Store.cmd("hdrWhite", { hdr: hdr.hdr, v: hdr.white, pq: hdr.pq })
        }
        Image {
            y: -hdrView.cutTop
            width: photoCanvas.place.width; height: photoCanvas.place.height
            // Only the HDR rendition: an SDR frame on an HDR10 swapchain would read as PQ.
            source: hdr.hdr ? Store.img("hdr") : ""
            fillMode: Image.Stretch
            cache: false
            smooth: true
            retainWhileLoading: true
        }
        CanvasPointer { anchors.fill: parent; canvas: photoCanvas; ox: photoCanvas.place.x; oy: photoCanvas.place.y + hdrView.cutTop }
        DropArea { anchors.fill: parent; onDropped: (drop) => Store.dropPaths(drop.urls) }
    }
    WindowContainer {
        id: hdrView
        window: hdr
        // A native window covers every Qt Quick item: it stops short of the legend and the zoom bar.
        readonly property real gap: 6
        readonly property real cutTop: legendBar.visible ? Math.max(0, legendBar.y + legendBar.height + gap - photoCanvas.place.y) : 0
        readonly property real cutBottom: zoomBar.visible && zoomBar.x < photoCanvas.place.x + photoCanvas.place.width
            ? Math.max(0, photoCanvas.place.y + photoCanvas.place.height - zoomBar.y + gap) : 0
        readonly property bool cut: cutTop > 0 || cutBottom > 0
        x: photoCanvas.place.x; y: photoCanvas.place.y + cutTop
        width: photoCanvas.place.width; height: Math.max(1, photoCanvas.place.height - cutTop - cutBottom)
        // Shown while it checks its swapchain (one frame), then only with HDR frames to show:
        // an SDR swapchain steps aside for the SDR photo under it.
        visible: photoCanvas.s.hdrPreview && photoCanvas.s.canvas === "image" && (probe.running || (hdr.hdr && Store.gen("hdr") > 0))
                 && !(photoCanvas.s.crop && photoCanvas.s.crop.editing) && !photoCanvas.s.compare && photoCanvas.s.tab !== "filters" && !Store.covered && !photoCanvas.overPhoto
    }
    // A menu, popup, dialog or tooltip over the photo; a tooltip on the sidebar leaves the HDR alone.
    readonly property bool overPhoto: !!Overlay.overlay && Overlay.overlay.children.some(c => c.visible && photoCanvas.hits(c))
    function hits(c) {
        const r = c.mapToItem(photoCanvas, 0, 0)
        return r.x < shown.x + shown.width && r.x + c.width > shown.x && r.y < shown.y + shown.height && r.y + c.height > shown.y
    }
    // Checks the swapchain when the preview is switched on and when the window changes screen;
    // a window that never draws (no screen to show it on) never answers and counts as SDR.
    Timer { id: probe; interval: 2000 }
    function reprobe() {
        if (!photoCanvas.previewOn) return
        hdr.reprobe()
        probe.restart()
    }
    readonly property bool previewOn: photoCanvas.s.hdrPreview && Store.gen("photo") > 0
    onPreviewOnChanged: reprobe()
    Connections { target: photoCanvas.Window.window; function onScreenChanged() { photoCanvas.reprobe() } }

    // The crop over the whole straightened frame, while editing it.
    Item {
        id: crop
        visible: photoCanvas.s.crop.editing && photoCanvas.s.canvas === "image"
        anchors.fill: parent
        readonly property var r: photoCanvas.s.crop.rect
        readonly property rect box: Qt.rect(photoCanvas.shown.x + crop.r[0] * photoCanvas.shown.width, photoCanvas.shown.y + crop.r[1] * photoCanvas.shown.height,
                                            crop.r[2] * photoCanvas.shown.width, crop.r[3] * photoCanvas.shown.height)
        Shape {
            anchors.fill: parent
            ShapePath {
                fillColor: "#8c000000"; strokeColor: "transparent"; fillRule: ShapePath.OddEvenFill
                PathRectangle { x: photoCanvas.shown.x; y: photoCanvas.shown.y; width: photoCanvas.shown.width; height: photoCanvas.shown.height }
                PathRectangle { x: crop.box.x; y: crop.box.y; width: crop.box.width; height: crop.box.height }
            }
            ShapePath {
                strokeColor: "#73ffffff"; strokeWidth: 1; fillColor: "transparent"
                PathMove { x: crop.box.x + crop.box.width / 3; y: crop.box.y }
                PathLine { relativeX: 0; relativeY: crop.box.height }
                PathMove { x: crop.box.x + crop.box.width * 2 / 3; y: crop.box.y }
                PathLine { relativeX: 0; relativeY: crop.box.height }
                PathMove { x: crop.box.x; y: crop.box.y + crop.box.height / 3 }
                PathLine { relativeX: crop.box.width; relativeY: 0 }
                PathMove { x: crop.box.x; y: crop.box.y + crop.box.height * 2 / 3 }
                PathLine { relativeX: crop.box.width; relativeY: 0 }
            }
        }
        Rectangle {
            x: crop.box.x; y: crop.box.y; width: crop.box.width; height: crop.box.height
            color: "transparent"; border.color: "#f2ffffff"; border.width: 1.5
        }
        Repeater {
            model: [[0, 0], [0.5, 0], [1, 0], [0, 0.5], [1, 0.5], [0, 1], [0.5, 1], [1, 1]]
            Rectangle {
                id: handle
                required property var modelData
                x: crop.box.x + crop.box.width * handle.modelData[0] - width / 2
                y: crop.box.y + crop.box.height * handle.modelData[1] - height / 2
                width: 8; height: 8; color: "white"; border.color: "#80000000"
            }
        }
        // The level line, while drawn.
        Shape {
            visible: levelDrag.active
            ShapePath {
                strokeColor: Theme.accent; strokeWidth: 2
                startX: levelDrag.from.x; startY: levelDrag.from.y
                PathLine { x: levelDrag.to.x; y: levelDrag.to.y }
            }
        }
        MouseArea {
            id: levelDrag
            anchors.fill: parent
            property point from
            property point to
            property bool active: false
            cursorShape: !!(photoCanvas.s.crop && photoCanvas.s.crop.levelling) ? Qt.CrossCursor : Qt.ArrowCursor
            onPressed: (e) => {
                from = to = Qt.point(e.x, e.y)
                active = !!(photoCanvas.s.crop && photoCanvas.s.crop.levelling)
                if (active) return
                const r = photoCanvas.shown
                Store.cmd("cropPress", { x: (e.x - r.x) / r.width, y: (e.y - r.y) / r.height, tx: 12 / r.width, ty: 12 / r.height })
            }
            onPositionChanged: (e) => {
                to = Qt.point(e.x, e.y)
                if (active) return
                Store.cmd("cropDrag", { dx: (e.x - from.x) / photoCanvas.shown.width, dy: (e.y - from.y) / photoCanvas.shown.height })
            }
            onReleased: {
                if (active) Store.cmd("cropLevel", { dx: to.x - from.x, dy: to.y - from.y })
                active = false
            }
        }
    }

    // What the clipping stripes mean, while they show.
    Rectangle {
        id: legendBar
        visible: photoCanvas.s.overlay && photoCanvas.s.canvas === "image"
        anchors { horizontalCenter: parent.horizontalCenter; top: parent.top; topMargin: 12 }
        width: legend.implicitWidth + 24; height: 32; radius: height / 2
        color: "#e0202020"
        Row {
            id: legend
            anchors.centerIn: parent
            spacing: 14
            Repeater {
                model: [["#ff2929", Store.tr("Clipped highlights")], ["#2e6bff", Store.tr("Crushed blacks")], ["#ffdb1a", Store.tr("Out of gamut")]]
                Row {
                    id: entry
                    required property var modelData
                    spacing: 6
                    Rectangle { width: 10; height: 10; radius: 2; color: entry.modelData[0]; anchors.verticalCenter: parent.verticalCenter }
                    Label { text: entry.modelData[1]; color: Theme.text; font.pixelSize: Theme.small }
                }
            }
        }
    }

    // Zoom controls, bottom right.
    Rectangle {
        id: zoomBar
        visible: photoCanvas.s.canvas === "image" && !photoCanvas.s.chart
        anchors { right: parent.right; bottom: parent.bottom; margins: 12 }
        width: zoomRow.implicitWidth + 8; height: zoomRow.implicitHeight + 4; radius: height / 2
        color: "#e0202020"
        Row {
            id: zoomRow
            anchors.centerIn: parent
            Icon { id: zoomOut; name: "zoom-out"; tip: Store.tr("Zoom out (Ctrl+−)"); onClicked: Store.cmd("zoom", { cmd: "out" }) }
            Label {
                width: 48; height: zoomOut.height
                horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
                text: (photoCanvas.s.zoomPercent || 0) + "%"; color: Theme.text; font.features: { "tnum": 1 }
            }
            Icon { name: "zoom-in"; tip: Store.tr("Zoom in (Ctrl++)"); onClicked: Store.cmd("zoom", { cmd: "in" }) }
            Icon { name: "zoom-fit-best"; tip: Store.tr("Fit (Ctrl+0)"); onClicked: Store.cmd("zoom", { cmd: "fit" }) }
            Icon { name: "zoom-original"; tip: Store.tr("Actual size (Ctrl+1)"); onClicked: Store.cmd("zoom", { cmd: "actual" }) }
        }
    }

    DropArea {
        anchors.fill: parent
        onDropped: (drop) => {
            Store.dropPaths(drop.urls)
        }
    }
}
