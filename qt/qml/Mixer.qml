pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import RawVibes

// Channel mixer: each output channel a mix of the scene's red, green and blue (100% of its own is no change).
ColumnLayout {
    id: m
    readonly property list<string> names: [Store.tr("Red"), Store.tr("Green"), Store.tr("Blue")]
    property int row: 0
    // A mask's mix: the switch is the photo's.
    property bool mask: false
    spacing: 6
    PreserveLuminance { visible: !m.mask }
    Toggles {
        Layout.fillWidth: true
        model: m.names
        current: m.row
        onPicked: (i) => m.row = i
    }
    Repeater {
        model: 3
        ValueSlider {
            required property int index
            Layout.fillWidth: true
            // Output rows start at 100% of their own channel.
            readonly property int coeff: m.row * 3 + index
            readonly property real base: m.row === index ? 100 : 0
            label: m.names[index]
            from: -200; to: 200; neutral: base
            track: Theme.mixTracks[index]
            value: base + ((Store.s.mixer || [])[coeff] || 0)
            onMoved: (v) => Store.cmd("mixer", { i: coeff, v: v - base })
        }
    }
    Caption { text: Store.tr("Each output channel is a mix of the scene's red, green and blue; 100% of its own channel is no change.") }
}
