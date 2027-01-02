pragma Singleton
import QtQuick

// Darkroom neutrals: greys without a cast, so they never tint how a photo's colour is judged.
// One accent, a safelight amber, marks what is active.
QtObject {
    readonly property color canvas: "#1c1c1c"
    readonly property color panel: "#242424"
    readonly property color raised: "#2c2c2c"
    readonly property color line: "#383838"
    readonly property color text: "#e8e8e8"
    readonly property color dim: "#9c9c9c"
    readonly property color faint: "#6a6a6a"
    readonly property color accent: "#e0a040"
    readonly property color accentInk: "#1c1c1c"
    // Colour labels, as the filmstrip and the bar over it mark a photo (None has no colour).
    readonly property var labels: ({ Red: "#e5534b", Yellow: "#e0c040", Green: "#57c46a", Blue: "#5b8def", Purple: "#b06ce0" })
    // White balance tracks: cool to warm, green to magenta.
    readonly property var temperatureTrack: ["#4f86e8", "#e8e8e8", "#f2b84b"]
    readonly property var tintTrack: ["#4cbf5a", "#e8e8e8", "#d85bd0"]
    // How much red, green or blue a mix takes.
    readonly property var mixTracks: [["#1b1b1b", "#e5534b"], ["#1b1b1b", "#57c46a"], ["#1b1b1b", "#5b8def"]]

    readonly property int radius: 6
    readonly property int radiusLarge: 10   // cards, toasts
    readonly property int radiusDialog: 12  // dialogs, popups
    readonly property int control: 30       // a compact control's height (Icon, Choice)
    readonly property int dialogMargin: 40  // what a large dialog leaves of the window, both sides
    readonly property int tiny: 9           // badges
    readonly property int small: 11
    readonly property int caption: 12       // explanatory text
    readonly property int body: 13
    readonly property int heading: 14
    readonly property int title: 17         // a dialog's title
}
