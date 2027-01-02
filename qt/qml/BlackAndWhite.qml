pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import RawVibes

// Black & white: how much of the scene's red, green and blue makes the grey, as a colour filter before the film did.
ColumnLayout {
    id: bw
    readonly property var s: Store.s
    readonly property list<string> names: [Store.tr("Red"), Store.tr("Green"), Store.tr("Blue")]
    // The engine keeps the distance from the luminance weights, which are no filter.
    readonly property var base: (Store.c.luma || [0.2126, 0.7152, 0.0722]).map((w) => Math.round(w * 1000) / 10)
    readonly property var weights: base.map((b, i) => b + ((s.mixer || [])[9 + i] || 0))
    // The classic filters, as the weights in percent. Each adds up to 100: none brightens a grey.
    readonly property var filters: [
        { name: Store.tr("No filter"), swatch: "#8a8a8a", weights: base },
        { name: Store.tr("Yellow"), swatch: "#f4dc4e", weights: [34, 66, 0] },
        { name: Store.tr("Orange"), swatch: "#ff9f3b", weights: [50, 50, 0] },
        { name: Store.tr("Red"), swatch: "#e5534b", weights: [100, 0, 0] },
        { name: Store.tr("Green"), swatch: "#57c46a", weights: [0, 100, 0] },
        { name: Store.tr("Blue"), swatch: "#5b8def", weights: [0, 0, 100] }
    ]
    function setWeight(i, v) { Store.cmd("mixer", { i: 9 + i, v: v - base[i] }) }
    spacing: 6
    Switch2 {
        title: Store.tr("Black & white")
        checked: bw.s.mixerMono === true
        onToggled: (on) => Store.cmd("mixerMono", { on: on })
    }
    ColumnLayout {
        Layout.fillWidth: true
        visible: bw.s.mixerMono === true
        spacing: 6
        Row {
            Layout.alignment: Qt.AlignHCenter
            spacing: 6
            Repeater {
                model: bw.filters
                Swatch {
                    required property var modelData
                    name: modelData.name
                    swatchColor: modelData.swatch
                    // None once a slider has moved away from them.
                    checked: modelData.weights.every((w, i) => Math.abs(w - bw.weights[i]) < 0.05)
                    onClicked: modelData.weights.forEach((w, i) => bw.setWeight(i, w))
                }
            }
        }
        Repeater {
            model: 3
            ValueSlider {
                required property int index
                Layout.fillWidth: true
                label: bw.names[index]
                from: -200; to: 200; neutral: bw.base[index]
                track: Theme.mixTracks[index]
                value: bw.weights[index]
                onMoved: (v) => bw.setWeight(index, v)
            }
        }
        PreserveLuminance {}
        Caption { text: Store.tr("Like a colour filter on black & white film: more red brightens skin and darkens skies.") }
        Caption { text: Store.tr("The tools that only change colours are off. To tone the photo, use the colour wheels or the red, green and blue curves.") }
    }
}
