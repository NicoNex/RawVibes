import QtQuick
import RawVibes

// One switch of the engine's, for the colour mix and for black & white.
Switch2 {
    title: Store.tr("Preserve luminance"); subtitle: Store.tr("The mix changes colour, not brightness")
    checked: Store.s.mixerFree !== true
    onToggled: (on) => Store.cmd("mixerFree", { on: !on })
}
