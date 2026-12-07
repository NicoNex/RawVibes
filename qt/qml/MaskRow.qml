import QtQuick
import QtQuick.Controls
import QtQuick.Controls.impl
import QtQuick.Layouts
import RawVibes

// A mask, or one of its shapes, in a list: icon, name and buttons.
Rectangle {
    id: row
    property string icon
    property string label
    property bool current: false
    property bool dim: false
    property bool ai: false
    property alias before: lead.data
    default property alias buttons: trail.data
    readonly property alias hovered: over.hovered
    signal picked()
    signal renamed()
    Layout.fillWidth: true
    implicitHeight: 34
    radius: Theme.radius
    color: current ? Theme.line : (over.hovered ? Theme.raised : "transparent")
    HoverHandler { id: over }
    // The focus first: a name being typed is this mask's, not the next one's.
    TapHandler {
        onTapped: { row.forceActiveFocus(); row.picked() }
        // As in other editors.
        onDoubleTapped: row.renamed()
    }
    RowLayout {
        anchors { fill: parent; leftMargin: 8; rightMargin: 2 }
        spacing: 6
        Row { id: lead; visible: children.length > 0 }
        IconImage { source: "qrc:/icons/" + row.icon + "-symbolic.svg"; sourceSize: Qt.size(16, 16); color: row.current ? Theme.accent : Theme.dim; opacity: row.dim ? 0.45 : 1 }
        Label { text: row.label; color: Theme.text; opacity: row.dim ? 0.45 : 1; elide: Text.ElideRight; Layout.fillWidth: true; font.pixelSize: Theme.body }
        AiBadge { visible: row.ai; opacity: row.dim ? 0.45 : 1 }
        Row { id: trail; spacing: 0 }
    }
    activeFocusOnTab: true
    border.color: activeFocus ? Theme.accent : "transparent"
    Keys.onSpacePressed: row.picked()
    Keys.onReturnPressed: row.picked()
    Accessible.role: Accessible.Button
    Accessible.name: label
    Accessible.onPressAction: row.picked()
}
