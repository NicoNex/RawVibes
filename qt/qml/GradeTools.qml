pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import RawVibes

// The grading tools: the grade's on the Grade tab, the selected mask's on the Masks tab (the editor
// publishes the values of the one shown).
ColumnLayout {
    id: tools
    readonly property var s: Store.s
    property bool mask: false
    readonly property bool mono: s.mixerMono === true
    // The colour tools come after the conversion, and act on nothing but colour.
    readonly property bool coloured: s.grey !== true
    spacing: 4

    // Reads Store, not the page: an inline component is a type of its own, outside the page's scope.
    component Param: ValueSlider {
        id: param
        property string key
        Layout.fillWidth: true
        value: (Store.s.params || {})[param.key] || 0
        onMoved: (v) => Store.cmd("set", { key: param.key, v: v })
    }

    Section {
        title: Store.tr("Warmth")
        eye: tools.mask ? "" : "g:WhiteBalance"
        Param { label: Store.tr("Temperature"); key: "temperature"; track: Theme.temperatureTrack }
        Param { label: Store.tr("Tint"); key: "tint"; track: Theme.tintTrack }
    }

    PhaseLabel { text: Store.tr("Primaries") }
    Section {
        title: Store.tr("Tone")
        eye: tools.mask ? "" : "g:Tone"
        Param { label: Store.tr("Exposure"); key: "exposure"; from: -3; to: 3; decimals: 2; unit: " EV" }
        Param { label: Store.tr("Contrast"); key: "contrast" }
        Param { label: Store.tr("Highlights"); key: "highlights" }
        Param { label: Store.tr("Shadows"); key: "shadows" }
        Param { label: Store.tr("Whites"); key: "whites" }
        Param { label: Store.tr("Blacks"); key: "blacks" }
    }
    Section {
        title: Store.tr("Curves")
        eye: tools.mask ? "" : "g:Curves"
        CurveEditor {
            Layout.fillWidth: true
            first: 0; last: 3
            names: ["Luma", Store.tr("Red"), Store.tr("Green"), Store.tr("Blue")]
            hint: Store.tr("Click to add a point, double-click or right-click to remove it")
        }
    }
    Section {
        title: Store.tr("Primary colour wheels")
        eye: tools.mask ? "" : "g:Wheels"
        GridLayout {
            Layout.fillWidth: true
            columns: 2
            columnSpacing: 10
            rowSpacing: 10
            Repeater {
                model: [Store.tr("Shadows"), Store.tr("Midtones"), Store.tr("Highlights"), Store.tr("Global")]
                ColumnLayout {
                    id: wheelCol
                    required property int index
                    required property string modelData
                    Layout.fillWidth: true
                    spacing: 4
                    readonly property var w: (tools.s.wheels || [])[index] || { x: 0, y: 0, luma: 0 }
                    Label { text: wheelCol.modelData; color: Theme.dim; font.pixelSize: Theme.small; font.weight: Font.DemiBold; Layout.alignment: Qt.AlignHCenter }
                    ColorWheel {
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: Math.min(implicitWidth, tools.width / 2 - 30); Layout.preferredHeight: Layout.preferredWidth
                        name: wheelCol.modelData
                        px: wheelCol.w.x; py: wheelCol.w.y
                        onMoved: (x, y) => Store.cmd("wheel", { i: wheelCol.index, x: x, y: y })
                    }
                    ValueSlider {
                        Layout.fillWidth: true
                        label: "Luma"
                        value: wheelCol.w.luma
                        onMoved: (v) => Store.cmd("wheelLuma", { i: wheelCol.index, v: v })
                    }
                }
            }
        }
        Caption { text: Store.tr("Drag a wheel's centre towards a colour to tint that range, away from it to remove it; Luma brightens or darkens it. Global moves the whole image. Double-click a wheel to reset it. For colourists: Shadows is lift, Midtones gamma, Highlights gain, Global offset.") }
    }
    Section {
        visible: !tools.mask
        title: Store.tr("Black & white")
        // One part of the grade with the mixer, and so one eye: on the section of the two that acts.
        eye: tools.mono ? "g:Mixer" : ""
        BlackAndWhite { Layout.fillWidth: true }
    }
    Section {
        title: Store.tr("Colour")
        eye: tools.mask ? "" : "g:Color"
        available: tools.coloured
        Param { label: Store.tr("Saturation"); key: "saturation" }
        Param { label: Store.tr("Vibrance"); key: "vibrance" }
        Param { label: Store.tr("Hue"); key: "hue"; from: -180; to: 180 }
        Param { label: Store.tr("Shadow saturation"); key: "sat_shadows" }
        Param { label: Store.tr("Highlight saturation"); key: "sat_highlights" }
    }

    PhaseLabel { text: Store.tr("Secondaries") }
    Section {
        title: Store.tr("Selective colour")
        eye: tools.mask ? "" : "g:Selective"
        available: tools.coloured
        Row {
            Layout.alignment: Qt.AlignHCenter
            spacing: 6
            Repeater {
                model: 8
                Swatch {
                    required property int index
                    name: (Store.c.bandNames || [])[index] || ""
                    swatchColor: ((Store.c.bands || [])[index] || { swatch: "transparent" }).swatch
                    checked: index === tools.s.band
                    onClicked: Store.cmd("band", { i: index })
                }
            }
        }
        Label {
            Layout.alignment: Qt.AlignHCenter
            text: (Store.c.bandNames || [])[tools.s.band || 0] || ""
            color: Theme.dim; font.pixelSize: Theme.small; font.weight: Font.DemiBold
        }
        Repeater {
            model: [[Store.tr("Hue"), "hue"], [Store.tr("Saturation"), "sat"], [Store.tr("Luminance"), "lum"]]
            ValueSlider {
                id: hueSlider
                required property int index
                required property var modelData
                Layout.fillWidth: true
                label: modelData[0]
                track: Store.c.bands ? Store.c.bands[tools.s.band || 0][modelData[1]] : []
                value: (tools.s.hue || [0, 0, 0])[index]
                onMoved: (v) => Store.cmd("hue", { k: hueSlider.index, v: v })
            }
        }
    }
    Section {
        title: Store.tr("Hue curves")
        eye: tools.mask ? "" : "g:HueCurves"
        available: tools.coloured
        open: false
        CurveEditor {
            Layout.fillWidth: true
            first: 4; last: 6
            names: [Store.tr("Hue vs Hue"), Store.tr("Hue vs Sat"), Store.tr("Lum vs Sat")]
            hint: Store.tr("The middle line is no change. Pull a hue up or down to shift it, saturate or desaturate it; Lum vs Sat works by brightness.")
        }
    }

    Section {
        title: Store.tr("Skin protection")
        eye: tools.mask ? "" : "g:Skin"
        available: tools.coloured
        Param { label: Store.tr("Protection"); key: "skin"; from: tools.mask ? -100 : 0 }
        Param { label: Store.tr("Evenness"); key: "skin_even"; from: tools.mask ? -100 : 0 }
        // Which hues are skin is the photo's.
        Param { visible: !tools.mask; label: Store.tr("Skin hue"); key: "skin_hue"; track: ["#c98a86", "#c79a72", "#bfa468"] }
        Param { visible: !tools.mask; label: Store.tr("Hue range"); key: "skin_range" }
        Switch2 {
            title: Store.tr("Show the skin found"); subtitle: Store.tr("All else turns grey")
            checked: tools.s.skinShow === true
            onToggled: (on) => Store.cmd("skinShow", { on: on })
        }
        Caption {
            text: tools.mask
                ? Store.tr("Added to the photo's own: below zero, the colour changes reach the skin here.")
                : Store.tr("Skin keeps the colour that warmth and tone give it, while the rest of the grade, the reference match and the LUTs change all around it. Evenness brings its reds and yellows together.")
        }
        Caption { visible: !tools.mask; text: Store.tr("Wood and sand can share skin's hues: to leave them out, protect an AI mask of the skin instead. All it finds counts as skin, even under coloured light.") }
    }

    PhaseLabel { text: Store.tr("Finishing") }
    Section {
        title: Store.tr("Film colour")
        eye: tools.mask ? "" : "g:Film"
        Param { label: Store.tr("Subtractive saturation"); key: "film_sat"; enabled: tools.coloured; track: ["#8a8580", "#b34a3c", "#5a1f2a"] }
        Param { label: Store.tr("Colour density"); key: "film_density"; enabled: tools.coloured; from: 0; track: ["#d9774f", "#7a2c22"] }
        Caption { text: Store.tr("Film makes colour by adding dye, so richer colours are also deeper. Subtractive saturation saturates the way dye does; density deepens saturated colours. Greys are untouched.") }
        Param { label: Store.tr("Soft light"); key: "soft_light"; from: 0 }
        Caption { text: Store.tr("Soft light deepens shadows and lifts highlights, as RawTherapee's; 30 is its default.") }
    }
    Section {
        title: Store.tr("Channel mixer")
        eye: tools.mask || tools.mono ? "" : "g:Mixer"
        // A mask's mix still acts with black & white switched off by its eye.
        available: tools.mask ? tools.coloured : !tools.mono
        open: false
        Mixer { Layout.fillWidth: true; mask: tools.mask }
    }
}
