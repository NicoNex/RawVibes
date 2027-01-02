pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import RawVibes

// Black & white: how much of the scene's red, green and blue makes the grey, as a colour filter before the film did.
ColumnLayout {
    id: bw
    readonly property var s: Store.s
    readonly property list<string> names: [Store.tr("Red"), Store.tr("Green"), Store.tr("Blue")]
    // The classic filters, as the weights in percent. The first is none: the engine keeps the distance from it.
    readonly property var filters: Store.c.monoFilters || [{ name: "", swatch: "transparent", weights: [0, 0, 0] }]
    readonly property var base: filters[0].weights
    readonly property var weights: base.map((b, i) => b + ((s.mixer || [])[9 + i] || 0))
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
