pragma Singleton
import QtQuick
import RawVibes

// The editor's state as Rust publishes it, and the one way to change it.
QtObject {
    readonly property var s: JSON.parse(Backend.state || "{}")
    // The LUT browser's cards: apart from `s`, which a slider tick publishes again.
    readonly property var gallery: JSON.parse(Backend.gallery || "[]")
    // The library, and its photos.
    readonly property var library: JSON.parse(Backend.library || "{}")
    readonly property var libraryPhotos: JSON.parse(Backend.libraryPhotos || "[]")
    // The filmstrip's cards, and the positions of those the filter shows: hidden photos get no card.
    readonly property var roll: JSON.parse(Backend.roll || "[]")
    readonly property var rollShown: roll.map((c, i) => c.shown !== false ? i : -1).filter(i => i >= 0)
    // The photos the filmstrip and the grid have on screen, as JSON: only those are read.
    property string stripSeen: "[]"
    property string gridSeen: "[]"
    readonly property string rollSeen: JSON.stringify(JSON.parse(stripSeen).concat(JSON.parse(gridSeen)))
    onRollSeenChanged: cmd("rollSeen", { ids: JSON.parse(rollSeen) })
    // The ids of `n` shown cards from the `first` on, as JSON.
    function rollIds(first, n) {
        const from = Math.max(0, Math.floor(first))
        return JSON.stringify(rollShown.slice(from, from + Math.ceil(n)).map(i => roll[i].id))
    }
    // What never changes while RawVibes runs (names, colours, choices): parsed once.
    readonly property var c: JSON.parse(Backend.constants || "{}")
    // The image provider's frames (key → generation): a new frame touches only the images showing it.
    readonly property var f: JSON.parse(Backend.frames || "{}")
    // The frames each render replaces (photo, hdr, scopes, lab): apart, so thumbnails do not rebind per frame.
    readonly property var lf: JSON.parse(Backend.live || "{}")
    readonly property var liveKeys: ["photo", "hdr", "hist", "wave", "vec", "lab"]
    // The generation of frame `key`, 0 until there is one.
    function gen(key) {
        return (liveKeys.indexOf(key) >= 0 ? lf : f)[key] || 0
    }
    // The Metadata tab's link to Preferences.
    signal prefsRequested()
    // F2: the selected mask's name, to type over.
    signal renameMask()
    // A toast is drawn over the photo: the HDR surface, a native window above every Qt Quick item,
    // steps aside for it (PhotoCanvas checks menus, dialogs and tooltips by where they are).
    property bool covered: false

    function cmd(name, args) {
        Backend.cmd(name, JSON.stringify(args === undefined ? {} : args))
    }
    // A file URL as a path: file:///home/x → /home/x, file:///C:/x → C:/x.
    function localPath(url) {
        let p = decodeURIComponent(url.toString().replace(/^file:\/\//, ""))
        return /^\/[A-Za-z]:/.test(p) ? p.substring(1) : p
    }
    // Files dropped on the window: added to the filmstrip, the first opened.
    function dropPaths(urls) {
        cmd("rollAdd", { paths: urls.map(localPath) })
    }
    // The URL of frame `key`, "" until there is one.
    function img(key) {
        const g = gen(key)
        return g ? "image://rv/" + key + "/" + g : ""
    }
    function tr(text) {
        return Backend.tr(text)
    }
}
