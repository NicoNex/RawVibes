pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtCore
import RawVibes

ApplicationWindow {
    id: win
    readonly property var s: Store.s
    width: 1480; height: 920
    minimumWidth: 960; minimumHeight: 600
    visible: true
    title: (win.s.hasPhoto ? win.s.title + " — " : "") + "RawVibes"
    color: Theme.canvas
    // Linux: the header bar is the title bar, as in GTK. Qt draws no decorations on a Vulkan window
    // (the HDR swapchain needs Vulkan), and GNOME none of its own.
    readonly property bool ownFrame: Qt.platform.os === "linux"
    // macOS: the header bar runs under the title bar, the traffic lights sit at its left end;
    // titlebar_mac.mm makes the title bar a toolbar's height, the lights centred in it, its title hidden.
    readonly property bool mac: Qt.platform.os === "osx"
    // Set by titlebar_mac.mm: the header's height that centres the traffic lights, and their right edge.
    property int lightsBand: 52
    property int lightsInset: 70
    property int lightsEdge: 20
    readonly property bool lights: mac && visibility !== Window.FullScreen
    flags: ownFrame ? Qt.Window | Qt.FramelessWindowHint
         : mac ? Qt.Window | Qt.ExpandedClientAreaHint | Qt.NoTitleBarBackgroundHint
         : Qt.Window
    topPadding: 0  // ApplicationWindow pads by the safe area: the title bar's height on macOS
    readonly property bool maximized: visibility === Window.Maximized || visibility === Window.FullScreen
    function toggleMaximized() { if (win.maximized) win.showNormal(); else win.showMaximized() }
    // The header's Export and Ctrl+E: the photo, or in LUT Lab the Lab's LUT.
    function exportMain() {
        if (Store.s.tab !== "lab") Store.cmd("exportPhoto", {})
        else if ((Store.s.lab || []).length > 0) Store.cmd("exportLut", { format: "cube", size: 33, what: "lab" })
    }
    palette {
        window: Theme.panel; windowText: Theme.text; base: Theme.canvas; text: Theme.text
        button: Theme.raised; buttonText: Theme.text; highlight: Theme.accent; highlightedText: Theme.accentInk
        // Basic style: highlighted and checked buttons draw in `dark` with `brightText`: the accent.
        brightText: Theme.accentInk
        placeholderText: Theme.faint; toolTipBase: Theme.raised; toolTipText: Theme.text; mid: Theme.line; dark: Theme.accent; light: Theme.line
    }
    font.pixelSize: Theme.body

    Settings {
        id: layout
        category: "window"
        property real sidebar: 380
        property bool stripHidden: false
        property bool scopesPinned: true
    }
    onClosing: Backend.shutdown()

    // Debugging aid, with RAWVIBES_DEBUG set: `--shot=<file.png>` saves the window once it settles, then quits;
    // `--tab=<tab>` opens a tab; `--do=<command>:<json>` runs commands; `--wait=<ms>` delays the shot.
    function arg(name) { return Store.c.debug ? (Qt.application.arguments.find(a => a.startsWith(name + "=")) || "").substring(name.length + 1) : "" }
    readonly property string shot: win.arg("--shot")
    Component.onCompleted: {
        if (!Store.c.debug) return
        const tab = win.arg("--tab")
        if (tab) Store.cmd("tab", { tab: tab })
        // `--do=<command>:<json>`: commands run once the photo has loaded (screenshots of a state).
        acts.list = Qt.application.arguments.filter(a => a.startsWith("--do=")).map(a => a.substring(5))
    }
    Timer {
        id: acts
        property list<string> list
        running: list.length > 0
        interval: 3500
        onTriggered: {
            for (const a of list) {
                const i = a.indexOf(":")
                Store.cmd(i < 0 ? a : a.substring(0, i), i < 0 ? {} : JSON.parse(a.substring(i + 1)))
            }
        }
    }
    Timer {
        running: win.shot !== ""
        interval: Number(win.arg("--wait") || 6000)
        onTriggered: root.grabToImage(r => { r.saveToFile(win.shot); Backend.shutdown(); Qt.quit() })
    }
    Connections { target: Store; function onPrefsRequested() { prefs.open() } }
    // From the Finder: see RvOpener.
    function openFiles(paths) { Store.cmd("rollAdd", { paths: paths }) }
    // Started with no photos (the Finder's come a moment later): back to where it was closed.
    Timer {
        running: true
        interval: 500
        onTriggered: if (win.library && !Store.library.dir) Store.cmd("libraryResume")
    }

    readonly property bool library: win.s.library === true
    Item {
    id: root
    anchors.fill: parent
    Library { anchors.fill: parent; visible: win.library; win: win }
    ColumnLayout {
    anchors.fill: parent
    visible: !win.library
    spacing: 0
    Rectangle {
        Layout.fillWidth: true
        // macOS: the traffic lights sit in the middle of the header.
        Layout.preferredHeight: win.lights ? win.lightsBand : 48
        color: Theme.panel
        Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Theme.line }
        // Under the buttons: dragging the bar moves the window, a double-click maximizes it.
        Item {
            anchors.fill: parent
            enabled: win.ownFrame || win.mac
            DragHandler { target: null; onActiveChanged: if (active) win.startSystemMove() }
            TapHandler { onDoubleTapped: win.toggleMaximized() }
        }
        RowLayout {
            id: bar
            // macOS: past the traffic lights by the gap between Open and Undo, the lights having no padding.
            anchors { fill: parent; leftMargin: win.lights ? win.lightsInset + group.width + 2 * bar.spacing + (open.width - open.size) / 2 : 8; rightMargin: win.lights ? win.lightsEdge : 8 }
            spacing: 2
            Icon { name: "go-previous"; tip: Store.tr("Back to the photos (Ctrl+B)"); onClicked: Store.cmd("libraryShow") }
            Icon { id: open; name: "document-open"; tip: Store.tr("Open Photo (Ctrl+O)"); onClicked: Store.cmd("open") }
            Item { id: group; implicitWidth: 6 }
            Icon { name: "edit-undo"; tip: Store.tr("Undo (Ctrl+Z)"); enabled: win.s.undo === true; onClicked: Store.cmd("undo") }
            Icon { name: "edit-redo"; tip: Store.tr("Redo (Ctrl+Shift+Z)"); enabled: win.s.redo === true; onClicked: Store.cmd("redo") }
            Icon { name: "edit-copy"; tip: Store.tr("Copy edits (Ctrl+Shift+C)"); enabled: win.s.hasPhoto === true; onClicked: Store.cmd("copyEdits") }
            Icon { name: "edit-paste"; tip: Store.tr("Paste edits (Ctrl+Shift+V)"); enabled: win.s.clipboard === true && win.s.hasPhoto === true; onClicked: Store.cmd("pasteEdits") }
            Icon {
                name: "media-playlist-repeat"
                tip: Store.tr("Paste edits to every photo in the filmstrip, crops kept")
                enabled: win.s.clipboard === true && Store.roll.length > 1
                onClicked: Store.cmd("pasteEditsAll")
            }
            Item { Layout.fillWidth: true }
            ColumnLayout {
                spacing: 0
                Label { id: photoTitle; Layout.alignment: Qt.AlignHCenter; text: win.s.hasPhoto ? win.s.title : "RawVibes"; color: Theme.text; font.weight: Font.DemiBold; elide: Text.ElideMiddle; Layout.maximumWidth: 360 }
                Label { Layout.alignment: Qt.AlignHCenter; visible: (win.s.photoInfo || "") !== ""; text: win.s.photoInfo || ""; color: Theme.dim; font.pixelSize: Theme.small; elide: Text.ElideRight; Layout.maximumWidth: photoTitle.Layout.maximumWidth }
            }
            Item { Layout.fillWidth: true }
            Icon {
                name: "camera-photo"
                tip: Store.tr("As in camera: white balance and exposure as shot")
                enabled: win.s.raw === true
                onClicked: Store.cmd("asInCamera")
            }
            Icon {
                name: "image-x-generic"
                tip: Store.tr("Test chart: shows what the LUT does to neutrals, hues and skin (T)")
                checkable: true; checked: win.s.chart === true
                onClicked: Store.cmd("chart", { on: !win.s.chart })
            }
            Icon {
                name: "view-dual"
                tip: Store.tr("Before / after (\\)")
                checkable: true; checked: win.s.compare === true
                onClicked: Store.cmd("compare", { on: !win.s.compare })
            }
            Icon {
                name: "dialog-warning"
                tip: Store.tr("Show clipping (C)")
                checkable: true; checked: win.s.overlay === true
                onClicked: Store.cmd("overlay", { on: !win.s.overlay })
            }
            Item { implicitWidth: 6 }
            Presets {}
            // Export: the photo, or (from the arrow) a LUT of the grade; in LUT Lab, the Lab's LUT.
            Row {
                id: exportBar
                readonly property bool lab: win.s.tab === "lab"
                spacing: 1
                Btn {
                    text: Store.tr("Export")
                    highlighted: true
                    enabled: exportBar.lab ? (win.s.lab || []).length > 0 : win.s.hasSource === true
                    tip: exportBar.lab ? Store.tr("Export the LUT Lab result · 33³ .cube (Ctrl+E)") : Store.tr("Export the edited photo (Ctrl+E)")
                    onClicked: win.exportMain()
                }
                Btn {
                    id: exportMore
                    width: 28
                    highlighted: true
                    enabled: exportBar.lab ? (win.s.lab || []).length > 0 : win.s.hasSource === true
                    icon.source: "qrc:/icons/pan-down-symbolic.svg"; icon.color: Theme.accentInk; icon.width: 12; icon.height: 12
                    tip: exportBar.lab ? Store.tr("LUT formats") : Store.tr("Photo and LUT formats")
                    onClicked: (exportBar.lab ? labExportMenu : exportMenu).popup(exportMore, 0, exportMore.height)
                }
                LutMenu { id: labExportMenu; what: "lab" }
                Menu {
                    id: exportMenu
                    Repeater {
                        model: Store.c.formats
                        MenuItem {
                            required property var modelData
                            text: modelData.name + "…"
                            onTriggered: Store.cmd("exportPhoto", { format: modelData.tag })
                        }
                    }
                    MenuSeparator {}
                    MenuItem { text: Store.tr("33³ .cube · cameras and monitors"); onTriggered: Store.cmd("exportLut", { format: "cube", size: 33, what: "grade" }) }
                    MenuItem { text: Store.tr("65³ .cube · grading and editing"); onTriggered: Store.cmd("exportLut", { format: "cube", size: 65, what: "grade" }) }
                    MenuItem { text: Store.tr("129³ .cube · maximum precision"); onTriggered: Store.cmd("exportLut", { format: "cube", size: 129, what: "grade" }) }
                    MenuSeparator {}
                    MenuItem { text: Store.tr("Panasonic VLT · 17³ .vlt"); onTriggered: Store.cmd("exportLut", { format: "vlt", size: 17, what: "grade" }) }
                    MenuItem { text: Store.tr("HALD CLUT · 64³ .png"); onTriggered: Store.cmd("exportLut", { format: "png", size: 64, what: "grade" }) }
                    MenuSeparator {}
                    MenuItem { text: Store.tr("HALD identity · .png"); onTriggered: Store.cmd("exportLut", { format: "png", size: 64, what: "identity" }) }
                }
            }
            Icon { id: menuBtn; name: "open-menu"; tip: Store.tr("Main Menu"); onClicked: mainMenu.popup(menuBtn, 0, menuBtn.height) }
            Icon {
                name: "sidebar-show-right"
                tip: Store.tr("Show panel")
                checkable: true; checked: sidebar.visible
                onClicked: sidebar.visible = !sidebar.visible
            }
            WindowButtons { win: win }
            Menu {
                id: mainMenu
                Menu {
                    title: Store.tr("Preview background")
                    Repeater {
                        model: [["default", Store.tr("Default")], ["black", Store.tr("Black")], ["white", Store.tr("White")]]
                        MenuItem {
                            required property var modelData
                            text: modelData[1]
                            checkable: true
                            checked: (win.s.prefs || {}).background === modelData[0]
                            onTriggered: Store.cmd("background", { name: modelData[0] })
                        }
                    }
                }
                MenuSeparator {}
                MenuItem { text: Store.tr("Copy Edits"); onTriggered: Store.cmd("copyEdits") }
                MenuItem { text: Store.tr("Paste Edits"); onTriggered: Store.cmd("pasteEdits") }
                MenuItem { text: Store.tr("Paste Edits to All Photos"); onTriggered: Store.cmd("pasteEditsAll") }
                MenuItem { text: Store.tr("Reset All Edits"); onTriggered: Store.cmd("resetAll") }
                MenuSeparator {}
                MenuItem { text: Store.tr("Merge Brackets to HDR…"); onTriggered: Store.cmd("mergeHdr") }
                MenuSeparator {}
                MenuItem { text: Store.tr("Fullscreen"); onTriggered: win.toggleFull() }
                MenuItem { text: Store.tr("Preferences"); onTriggered: prefs.open() }
                MenuItem { text: Store.tr("Keyboard Shortcuts"); onTriggered: keys.open() }
                MenuItem { text: Store.tr("About RawVibes"); onTriggered: about.open() }
            }
        }
    }

    SplitView {
        Layout.fillWidth: true
        Layout.fillHeight: true
        orientation: Qt.Horizontal
        handle: Rectangle {
            implicitWidth: 5
            color: SplitHandle.pressed || SplitHandle.hovered ? Theme.line : Theme.panel
            Accessible.name: Store.tr("Resize the sidebar")
        }
        ColumnLayout {
            SplitView.fillWidth: true
            spacing: 0
            StackLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                currentIndex: win.s.tab === "lab" ? 2 : (win.s.grid ? 1 : 0)
                PhotoCanvas {}
                RollGrid {}
                LabCanvas {}
            }
            // Under the photo, as in GTK: its stars and label, and the filmstrip's collapse toggle.
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: Theme.control + 4
                visible: Store.roll.length > 0
                color: Theme.panel
                Rectangle { width: parent.width; height: 1; color: Theme.line }
                Marks {
                    anchors { left: parent.left; leftMargin: 8; verticalCenter: parent.verticalCenter }
                    visible: win.s.hasPhoto === true
                }
                Icon {
                    anchors { right: parent.right; rightMargin: 8; verticalCenter: parent.verticalCenter }
                    implicitWidth: 24; implicitHeight: 24; size: 14
                    name: layout.stripHidden ? "go-up" : "go-down"
                    tip: layout.stripHidden ? Store.tr("Show the filmstrip") : Store.tr("Hide the filmstrip")
                    onClicked: layout.stripHidden = !layout.stripHidden
                }
            }
            Filmstrip {
                id: strip
                Layout.fillWidth: true
                visible: !layout.stripHidden && Store.roll.length > 0
            }
        }
        Rectangle {
            id: sidebar
            SplitView.preferredWidth: layout.sidebar
            SplitView.minimumWidth: 300
            SplitView.maximumWidth: 720
            onWidthChanged: if (visible && width >= SplitView.minimumWidth) layout.sidebar = width
            color: Theme.panel
            Sidebar { anchors.fill: parent; pinned: layout.scopesPinned; onPinToggled: layout.scopesPinned = !layout.scopesPinned }
        }
    }

    }
    }
    // Without the system's frame: its edges and corners resize the window.
    component Grip: Item {
        id: grip
        property int edges
        z: 100
        visible: win.ownFrame && !win.maximized
        HoverHandler {
            cursorShape: grip.edges === (Qt.LeftEdge | Qt.TopEdge) || grip.edges === (Qt.RightEdge | Qt.BottomEdge) ? Qt.SizeFDiagCursor
                       : grip.edges === (Qt.RightEdge | Qt.TopEdge) || grip.edges === (Qt.LeftEdge | Qt.BottomEdge) ? Qt.SizeBDiagCursor
                       : grip.edges & (Qt.LeftEdge | Qt.RightEdge) ? Qt.SizeHorCursor : Qt.SizeVerCursor
        }
        DragHandler { target: null; onActiveChanged: if (active) win.startSystemResize(grip.edges) }
    }
    Grip { edges: Qt.LeftEdge; width: 5; anchors { left: parent.left; top: parent.top; bottom: parent.bottom } }
    Grip { edges: Qt.RightEdge; width: 5; anchors { right: parent.right; top: parent.top; bottom: parent.bottom } }
    Grip { edges: Qt.TopEdge; height: 5; anchors { left: parent.left; right: parent.right; top: parent.top } }
    Grip { edges: Qt.BottomEdge; height: 5; anchors { left: parent.left; right: parent.right; bottom: parent.bottom } }
    Grip { edges: Qt.LeftEdge | Qt.TopEdge; width: 10; height: 10; anchors { left: parent.left; top: parent.top } }
    Grip { edges: Qt.RightEdge | Qt.TopEdge; width: 10; height: 10; anchors { right: parent.right; top: parent.top } }
    Grip { edges: Qt.LeftEdge | Qt.BottomEdge; width: 10; height: 10; anchors { left: parent.left; bottom: parent.bottom } }
    Grip { edges: Qt.RightEdge | Qt.BottomEdge; width: 10; height: 10; anchors { right: parent.right; bottom: parent.bottom } }

    function toggleFull() { win.visibility = win.visibility === Window.FullScreen ? Window.Windowed : Window.FullScreen }

    Binding {
        target: Store; property: "covered"
        value: toasts.count > 0
    }
    Toasts {
        id: toasts
        anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: strip.visible ? strip.height + 16 : 16 }
        z: 10
    }
    Dialogs {}
    ExportDialog {}
    PrefsDialog { id: prefs }
    ShortcutsDialog { id: keys; table: win.shortcuts }
    DialogShell {
        id: about
        width: 420
        standardButtons: Dialog.Close
        ColumnLayout {
            anchors.fill: parent
            spacing: 8
            Label { text: "RawVibes"; color: Theme.text; font.pixelSize: 22; font.weight: Font.Bold }
            Caption { text: Store.tr("RAW development, colour grading and 3D .cube LUT creation, GPU accelerated (Vulkan/Metal).") }
            Caption { text: "GPL-3.0-or-later · Qt 6" }
        }
    }

    // Keyboard, as the GTK interface: one table for the shortcuts and the help that lists them.
    // `shown` is how the help writes the keys (empty: not listed); `when` gates a shortcut; `lib` ones are the
    // library's, `both` ones work in both, the others are the editor's.
    readonly property var shortcuts: [
        { keys: [StandardKey.Open], shown: "Ctrl+O", label: Store.tr("Open Photo"), act: () => Store.cmd("open") },
        { keys: ["Ctrl+Z"], shown: "Ctrl+Z", label: Store.tr("Undo"), act: () => Store.cmd("undo") },
        { keys: ["Ctrl+Shift+Z", "Ctrl+Y"], shown: "Ctrl+Shift+Z", label: Store.tr("Redo"), act: () => Store.cmd("redo") },
        { keys: ["Ctrl+Shift+C"], shown: "Ctrl+Shift+C", label: Store.tr("Copy edits"), act: () => Store.cmd("copyEdits") },
        { keys: ["Ctrl+Shift+V"], shown: "Ctrl+Shift+V", label: Store.tr("Paste edits"), act: () => Store.cmd("pasteEdits") },
        { keys: ["1", "2", "3", "4", "5"], shown: "1–5", label: Store.tr("Stars"), act: (k) => Store.cmd("rate", { n: Number(k), toggle: false }) },
        { keys: ["0"], shown: "0", label: Store.tr("No stars"), act: () => Store.cmd("rate", { n: 0, toggle: false }) },
        { keys: ["6", "7", "8", "9"], shown: "6–9", label: Store.tr("Colour label: red, yellow, green, blue"),
          act: (k) => Store.cmd("mark", { label: ["Red", "Yellow", "Green", "Blue"][Number(k) - 6] }) },
        { both: true, keys: ["F11"], shown: "F11", label: Store.tr("Fullscreen"), act: () => win.toggleFull() },
        { keys: ["Ctrl+E"], shown: "Ctrl+E", label: Store.tr("Export photo"), act: () => win.exportMain() },
        { keys: ["Ctrl+Shift+E"], shown: "Ctrl+Shift+E", label: Store.tr("Export LUT · 33³ .cube"), act: () => Store.cmd("exportLut", { format: "cube", size: 33, what: "grade" }) },
        { keys: ["\\"], shown: "\\", label: Store.tr("Before / after"), act: () => Store.cmd("compare", { on: !win.s.compare }) },
        { keys: ["T"], shown: "T", label: Store.tr("Test chart"), act: () => Store.cmd("chart", { on: !win.s.chart }) },
        { keys: ["C"], shown: "C", label: Store.tr("Show clipping"), act: () => Store.cmd("overlay", { on: !win.s.overlay }) },
        { keys: ["K"], shown: "K", label: Store.tr("Skin tone line"), act: () => Store.cmd("skin", { on: !win.s.skin }) },
        { keys: ["G"], shown: "G", label: Store.tr("Grid of all photos"), act: () => { if (Store.roll.length > 1) Store.cmd("grid", { on: !win.s.grid }) } },
        { keys: ["R"], shown: "R", label: Store.tr("Edit crop"), act: () => Store.cmd("cropEdit", { on: !(win.s.crop && win.s.crop.editing) }) },
        // Escape and Enter belong to a focused field, list or open dialog first (Qt gives shortcuts these keys before them).
        { keys: ["Escape"], shown: "Esc", label: Store.tr("Cancel crop"), when: () => win.keysFree, act: () => Store.cmd("escape") },
        { keys: ["Return", "Enter"], shown: "Enter", label: Store.tr("Apply crop"), when: () => win.keysFree && !!(win.s.crop && win.s.crop.editing), act: () => Store.cmd("cropEdit", { on: false }) },
        { keys: ["Ctrl+0"], shown: "Ctrl+0", label: Store.tr("Zoom to fit"), act: () => Store.cmd("zoom", { cmd: "fit" }) },
        { keys: ["Ctrl+1"], shown: "Ctrl+1", label: Store.tr("Actual size"), act: () => Store.cmd("zoom", { cmd: "actual" }) },
        { keys: [StandardKey.ZoomIn, "Ctrl+="], shown: "Ctrl++", label: Store.tr("Zoom in"), act: () => Store.cmd("zoom", { cmd: "in" }) },
        { keys: [StandardKey.ZoomOut], shown: "Ctrl+−", label: Store.tr("Zoom out"), act: () => Store.cmd("zoom", { cmd: "out" }) },
        { keys: ["Ctrl+S"], shown: "Ctrl+S", label: Store.tr("Save preset"), act: () => Store.cmd("presetSave") },
        { keys: ["Alt+1"], shown: "Alt+1", label: Store.tr("Photo view"), act: () => Store.cmd("tab", { tab: "photo" }) },
        { keys: ["Alt+2"], shown: "Alt+2", label: Store.tr("Grade view"), act: () => Store.cmd("tab", { tab: "grade" }) },
        { keys: ["Alt+3"], shown: "Alt+3", label: Store.tr("Masks view"), act: () => Store.cmd("tab", { tab: "masks" }) },
        { keys: ["O"], shown: "O", label: Store.tr("Show the mask overlay"), when: () => win.s.tab === "masks", act: () => Store.cmd("mask", { edit: { Show: !win.s.masks.show } }) },
        { keys: ["F2"], shown: "F2", label: Store.tr("Rename the mask"), when: () => win.s.tab === "masks", act: () => Store.renameMask() },
        { keys: ["Delete"], shown: "Del", label: Store.tr("Delete the mask"), when: () => win.s.tab === "masks" && win.keysFree, act: () => Store.cmd("mask", { edit: "DeleteSelected" }) },
        { keys: ["["], shown: "[", label: Store.tr("Smaller brush"), when: () => win.s.tab === "masks", act: () => Store.cmd("mask", { edit: { Brush: ["Size", win.s.masks.brush.size - 4] } }) },
        { keys: ["]"], shown: "]", label: Store.tr("Larger brush"), when: () => win.s.tab === "masks", act: () => Store.cmd("mask", { edit: { Brush: ["Size", win.s.masks.brush.size + 4] } }) },
        { keys: ["A"], shown: "A", label: Store.tr("Brush follows edges"), when: () => win.s.tab === "masks", act: () => Store.cmd("mask", { edit: { Follow: !win.s.masks.brush.follow } }) },
        { keys: ["Alt+4"], shown: "Alt+4", label: Store.tr("Metadata view"), act: () => Store.cmd("tab", { tab: "meta" }) },
        { keys: ["Alt+5"], shown: "Alt+5", label: Store.tr("LUT Lab view"), act: () => Store.cmd("tab", { tab: "lab" }) },
        { keys: ["B"], shown: "B", label: Store.tr("Browse LUTs"), act: () => Store.cmd("browse", { on: !win.s.browsing }) },
        { keys: ["Ctrl+F"], shown: "Ctrl+F", label: Store.tr("Search LUTs"), act: () => { Store.cmd("tab", { tab: "grade" }); Store.cmd("browse", { on: true }) } },
        { keys: ["F5"], shown: "F5", label: Store.tr("Reload LUTs"), act: () => Store.cmd("reload") },
        { keys: ["Ctrl+,"], shown: "Ctrl+,", label: Store.tr("Preferences"), act: () => prefs.open() },
        { lib: true, keys: [StandardKey.Open], shown: "Ctrl+O", label: Store.tr("Open a folder"), act: () => Store.cmd("libraryChoose") },
        { lib: true, keys: ["Alt+Up"], shown: "Alt+↑", label: Store.tr("Folder above"), act: () => Store.cmd("library", { act: "Up" }) },
        { lib: true, keys: ["Left", "Right"], shown: "← →", label: Store.tr("Previous and next photo"), when: () => !!Store.library.large, act: (k) => Store.cmd("library", { act: { Step: k === "Left" ? -1 : 1 } }) },
        { lib: true, keys: ["Space"], shown: Store.tr("Space"), label: Store.tr("Select or unselect the photo"), when: () => !!Store.library.large, act: () => Store.cmd("library", { act: "ToggleShown" }) },
        { lib: true, keys: ["1", "2", "3", "4", "5"], shown: "1–5", label: Store.tr("Stars"), when: () => !!Store.library.large, act: (k) => Store.cmd("libraryRate", { at: Store.library.large.at, n: Number(k), toggle: false }) },
        { lib: true, keys: ["0"], shown: "0", label: Store.tr("No stars"), when: () => !!Store.library.large, act: () => Store.cmd("libraryRate", { at: Store.library.large.at, n: 0, toggle: false }) },
        { lib: true, keys: ["Escape", "Return", "Backspace"], shown: "Esc", label: Store.tr("Back to the grid"), when: () => !!Store.library.large && !win.overlayOpen, act: () => Store.cmd("library", { act: { Preview: null } }) },
        { lib: true, keys: ["Ctrl+A"], shown: "Ctrl+A", label: Store.tr("Select all"), act: () => Store.cmd("library", { act: "All" }) },
        { lib: true, keys: ["Ctrl+Return", "Ctrl+Enter"], shown: "Ctrl+Enter", label: Store.tr("Edit the selected photos"), act: () => Store.cmd("libraryEdit") },
        { lib: true, keys: ["F5"], shown: "F5", label: Store.tr("Read the folder again"), act: () => Store.cmd("library", { act: "Reload" }) },
        { keys: ["Ctrl+B"], shown: "Ctrl+B", label: Store.tr("Back to the photos"), act: () => Store.cmd("libraryShow") },
        { keys: ["Ctrl+?"], shown: "Ctrl+?", label: Store.tr("Keyboard Shortcuts"), act: () => keys.open() },
    ]
    // A menu, popup or dialog is open (a tooltip is not: keys still work under it).
    readonly property bool overlayOpen: !!Overlay.overlay && Overlay.overlay.children.some(c => c.visible && c.objectName !== "ToolTip")
    readonly property bool keysFree: !(activeFocusItem && ("cursorPosition" in activeFocusItem || activeFocusItem instanceof GridView))
                                     && !win.overlayOpen
    Repeater {
        model: win.shortcuts.length
        Item {
            id: shortcut
            required property int index
            readonly property var entry: win.shortcuts[index]
            // One Shortcut per key, so an action can tell which (stars, labels).
            Repeater {
                model: shortcut.entry.keys.length
                Item {
                    id: key
                    required property int index
                    Shortcut {
                        context: Qt.ApplicationShortcut
                        sequences: [shortcut.entry.keys[key.index]]
                        enabled: (shortcut.entry.both === true || (shortcut.entry.lib === true) === win.library) && (!shortcut.entry.when || shortcut.entry.when())
                        onActivated: shortcut.entry.act(String(shortcut.entry.keys[key.index]))
                    }
                }
            }
        }
    }
}
