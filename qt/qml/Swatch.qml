import QtQuick
import QtQuick.Controls.Basic
import RawVibes

// One colour of a row to pick from, ringed while picked (`checked`).
AbstractButton {
    id: swatch
    property string name
    property color swatchColor
    width: 22; height: 22
    opacity: enabled ? 1 : 0.4
    Accessible.name: name
    ToolTip.visible: hovered; ToolTip.text: name; ToolTip.delay: 500
    background: Rectangle {
        radius: width / 2; color: swatch.swatchColor
        border.color: swatch.checked ? Theme.text : (swatch.visualFocus ? Theme.accent : "transparent")
        border.width: 2
    }
}
