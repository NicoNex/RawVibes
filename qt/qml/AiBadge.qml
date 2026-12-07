import QtQuick
import QtQuick.Controls
import RawVibes

// Marks what AI finds.
Label {
    text: Store.tr("AI")
    color: Theme.accent
    font.pixelSize: Theme.tiny; font.weight: Font.Bold
    leftPadding: 3; rightPadding: 3; topPadding: 1; bottomPadding: 1
    background: Rectangle { radius: 4; color: Qt.alpha(Theme.accent, 0.18) }
}
