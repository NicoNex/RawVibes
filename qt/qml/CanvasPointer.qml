import QtQuick
import RawVibes

// The canvas's pointer: zoom on the wheel, pan by dragging, double-click for 100%, click to pick a grey,
// drag the before/after split. In `canvas` coordinates, shifted by (ox, oy) when laid over part of it
// (the HDR surface, a native window that takes the pointer itself).
MouseArea {
    id: pt
    required property var canvas
    property real ox: 0
    property real oy: 0
    readonly property var s: Store.s
    enabled: !(s.crop && s.crop.editing)
    acceptedButtons: Qt.LeftButton | Qt.MiddleButton
    hoverEnabled: true
    // The Filters tab's tools: their state on the canvas, null elsewhere.
    readonly property var tools: s.filters ? s.filters.canvas : null
    readonly property var cursors: ({ crosshair: Qt.CrossCursor, none: Qt.BlankCursor, move: Qt.SizeAllCursor, grab: Qt.OpenHandCursor, pointer: Qt.PointingHandCursor })
    property bool drawing: false
    cursorShape: tools && cursors[s.filters.cursor] !== undefined ? cursors[s.filters.cursor] : s.picker ? Qt.CrossCursor : (s.zoomed ? (pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor) : Qt.ArrowCursor)
    property point last
    property bool splitting: false
    // A press that became a pan or a split drag is not a click (no grey picked where it ends).
    property real travelled: 0
    function at(e) { return canvas.area(e.x + ox, e.y + oy) }
    function setSplit(x) {
        Store.cmd("split", { x: Math.max(0, Math.min(1, (x + ox - canvas.shown.x) / canvas.shown.width)) })
    }
    onPressed: (e) => {
        last = Qt.point(e.x, e.y)
        travelled = 0
        splitting = s.compare && e.button === Qt.LeftButton
        if (splitting) setSplit(e.x)
        // Whether the press is a filter's or pans the view, the editor says.
        drawing = tools !== null && e.button === Qt.LeftButton
        if (drawing) {
            forceActiveFocus()  // a name being typed is done
            const p = at(e)
            Store.cmd("filterPress", { x: p.x, y: p.y, tol: 12 * canvas.dpr, erase: (e.modifiers & Qt.AltModifier) !== 0 })
        }
    }
    onReleased: (e) => {
        if (!drawing) return
        drawing = false
        const p = at(e)
        Store.cmd("filterRelease", { x: p.x, y: p.y, tol: 4 * canvas.dpr })
    }
    onCanceled: drawing = false
    onPositionChanged: (e) => {
        if (!pressed) {
            if (!tools) return
            const p = at(e)
            return Store.cmd("filterHover", { x: p.x, y: p.y, tol: 12 * canvas.dpr })
        }
        travelled += Math.abs(e.x - last.x) + Math.abs(e.y - last.y)
        if (splitting) { last = Qt.point(e.x, e.y); return setSplit(e.x) }
        if (drawing) {
            const p = at(e)
            Store.cmd("filterMove", { x: p.x, y: p.y, snap: (e.modifiers & Qt.ShiftModifier) !== 0 })
        }
        const d = { dx: (e.x - last.x) * canvas.dpr, dy: (e.y - last.y) * canvas.dpr }
        last = Qt.point(e.x, e.y)
        Store.cmd("zoom", { cmd: "pan", dx: d.dx, dy: d.dy, button: e.buttons & Qt.MiddleButton ? 2 : 1 })
    }
    onClicked: (e) => {
        // The middle button only pans: its click picks no grey.
        if (travelled > 4 || e.button !== Qt.LeftButton) return
        const p = at(e)
        Store.cmd("canvasClick", { x: p.x, y: p.y })
    }
    onDoubleClicked: (e) => { const p = at(e); Store.cmd("zoom", { cmd: "toggle", x: p.x, y: p.y }) }
    // Wheel steps summed over a frame: a fast or high-resolution wheel sends one zoom, not one per event.
    property real wheelSteps: 0
    property point wheelAt
    onWheel: (e) => {
        // Ctrl+wheel: the brush's size; Shift+wheel: its feather.
        const turned = e.angleDelta.y || e.angleDelta.x
        if (tools && s.filters.painting && (e.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))) {
            const b = s.filters.brush, d = turned / 120
            if (e.modifiers & Qt.ControlModifier) Store.cmd("filter", { edit: { Brush: ["Size", b.size + 4 * d] } })
            else Store.cmd("filter", { edit: { Brush: ["Feather", Math.max(0, Math.min(100, b.feather + 5 * d))] } })
            return
        }
        if (e.angleDelta.y === 0) return
        wheelSteps -= e.angleDelta.y / 120
        wheelAt = at(e)
        wheelSend.start()
    }
    Timer {
        id: wheelSend
        interval: 16
        onTriggered: {
            Store.cmd("zoom", { cmd: "scroll", dy: pt.wheelSteps, x: pt.wheelAt.x, y: pt.wheelAt.y })
            pt.wheelSteps = 0
        }
    }
}
