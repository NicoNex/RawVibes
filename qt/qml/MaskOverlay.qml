pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes
import RawVibes

// The masks on the photo: the selected one's lines and handles, the others' pins, the brush. Only with
// the pointer on the photo: while the sliders are used nothing covers it.
Item {
    id: ov
    required property var canvas
    required property var pointer
    readonly property var t: pointer.tools
    readonly property var none: []
    visible: t !== null && canvas.s.canvas === "image" && (pointer.containsMouse || pointer.drawing)
    clip: true
    function px(v) { return v / ov.canvas.dpr + ov.canvas.margin }

    // A light line on a dark one: seen on any photo.
    component Line: Shape {
        id: ln
        property var points: []
        property bool dashed: false
        preferredRendererType: Shape.CurveRenderer
        readonly property var path: points.map(p => Qt.point(ov.px(p[0]), ov.px(p[1])))
        ShapePath { strokeColor: "#73000000"; strokeWidth: 3.5; fillColor: "transparent"; PathPolyline { path: ln.path } }
        ShapePath {
            strokeColor: "#f2ffffff"; strokeWidth: 1.5; fillColor: "transparent"
            strokeStyle: ln.dashed ? ShapePath.DashLine : ShapePath.SolidLine
            dashPattern: [3.5, 2.5]
            PathPolyline { path: ln.path }
        }
    }
    component Dot: Rectangle {
        id: dot
        property var at: [0, 0]
        x: ov.px(dot.at[0]) - width / 2; y: ov.px(dot.at[1]) - height / 2
        height: width; radius: width / 2
        border.color: "#99000000"; border.width: 1.5
    }
    component Ring: Item {
        id: ring
        property real r: 0
        property bool dashed: false
        x: ov.pointer.mouseX; y: ov.pointer.mouseY
        Shape {
            preferredRendererType: Shape.CurveRenderer
            ShapePath { strokeColor: "#73000000"; strokeWidth: 3.5; fillColor: "transparent"; PathAngleArc { radiusX: ring.r; radiusY: ring.r; sweepAngle: 360 } }
            ShapePath {
                strokeColor: "#f2ffffff"; strokeWidth: 1.5; fillColor: "transparent"
                strokeStyle: ring.dashed ? ShapePath.DashLine : ShapePath.SolidLine
                dashPattern: [3.5, 2.5]
                PathAngleArc { radiusX: ring.r; radiusY: ring.r; sweepAngle: 360 }
            }
        }
    }

    // By count: an item lives as long as there are as many, so a drag only moves it.
    Repeater {
        model: ov.t ? ov.t.lines.length : 0
        Line {
            required property int index
            readonly property var line: ov.t ? ov.t.lines[index] : undefined
            points: line ? line.points : ov.none
            dashed: line ? line.dashed : false
        }
    }
    Repeater {
        model: ov.t ? ov.t.pins.length : 0
        Dot {
            required property int index
            readonly property var pin: ov.t ? ov.t.pins[index] : undefined
            at: pin ? pin.at : [0, 0]
            width: 12
            color: pin && pin.on ? "#d9d9d9" : "#737373"
        }
    }
    Repeater {
        model: ov.t ? ov.t.grips.length : 0
        Dot {
            required property int index
            readonly property var grip: ov.t ? ov.t.grips[index] : undefined
            at: grip ? grip.at : [0, 0]
            width: grip && grip.move ? 14 : 11
            color: grip && grip.move ? Theme.accent : "white"
        }
    }
    Item {
        id: brush
        visible: ov.t !== null && ov.t.brush !== null
        readonly property var b: ov.canvas.s.masks ? ov.canvas.s.masks.brush : ({ feather: 0, erase: false })
        readonly property real r: ov.t && ov.t.brush !== null ? ov.t.brush / ov.canvas.dpr : 0
        Ring { r: brush.r }
        Ring { r: brush.r * (1 - brush.b.feather / 100); dashed: true; visible: r > 2 && brush.b.feather > 0 }
        // What it paints is like what is here.
        Ring { r: 8; visible: brush.b.follow === true }
        // Plus paints, minus erases.
        Item {
            x: ov.pointer.mouseX; y: ov.pointer.mouseY
            Rectangle { x: -5; y: -1.5; width: 10; height: 3; color: "white"; border.color: "#99000000"; border.width: 0.5 }
            Rectangle { visible: !brush.b.erase; x: -1.5; y: -5; width: 3; height: 10; color: "white"; border.color: "#99000000"; border.width: 0.5 }
        }
    }
}
