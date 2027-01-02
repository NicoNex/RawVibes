import Observation
import SwiftUI

/// One frame of the editor ("photo", "small/<id>", "roll/3"…): an object of its own, so a view redraws
/// only when its frame changes, not when any of the thousands of thumbnails does.
@Observable final class Frame {
    var image: CGImage?
}

/// A dialog the editor asked for (`shell/src/app.rs`, `App::ask`); answered with `Engine.answer`.
struct DialogRequest: Identifiable {
    let id: Int
    let kind: String
    let options: JSON
}

struct Toast: Identifiable, Equatable {
    let id = UUID()
    let text: String
    /// A button's label, empty for none; pressing it sends `toastAction` with `actionID`.
    let action: String
    let actionID: Int32
}

/// The editor's state, one observed slot per top-level key: a view redraws only when a key it reads changes,
/// not on every slider tick's publish. Read as JSON: `s["develop"]["kelvin"]`.
final class Doc {
    @Observable final class Slot {
        var value: JSON = .null
    }

    private var slots: [String: Slot] = [:]

    subscript(key: String) -> JSON { slot(key).value }

    private func slot(_ key: String) -> Slot {
        if let s = slots[key] { return s }
        let s = Slot()
        slots[key] = s
        return s
    }

    /// Only the keys whose value changed are written, so only their readers redraw.
    func update(_ doc: JSON) {
        guard case .object(let o) = doc else { return }
        for (k, v) in o where slot(k).value != v { slot(k).value = v }
        for (k, s) in slots where o[k] == nil && s.value != .null { s.value = .null }
    }
}

/// The Rust editor (`ffi/src/lib.rs`) as SwiftUI sees it: what QML's `Store` is to the Qt interface.
@Observable final class Engine {
    static let shared = Engine()

    /// The editor's state, its constants, and the documents published apart from it (see `shell/src/view.rs`).
    let s = Doc()
    private(set) var c: JSON = .null
    private(set) var library: JSON = .null
    private(set) var libraryPhotos: [JSON] = []
    private(set) var roll: [JSON] = []
    /// The filmstrip cards the filter shows, with their places in `roll`.
    private(set) var rollShown: [(at: Int, card: JSON)] = []
    /// The colour labels' colours, by key (None has none).
    private(set) var labelColours: [String: Color] = [:]
    /// The hue curves' axis (`hueStrip`), parsed once.
    private(set) var hueStrip: [Color] = []
    private(set) var gallery: [JSON] = []
    /// The LUT cards the search and folder show, with their places in `gallery`.
    private(set) var galleryShown: [(at: Int, card: JSON)] = []
    var dialog: DialogRequest?
    private(set) var toasts: [Toast] = []
    /// Preferences asked for from inside a page (iPadOS: a sheet; the Mac has its Settings window).
    var showPrefs = false
    /// The keyboard shortcuts asked for (iPadOS: a sheet; the Mac has a window of its own).
    var showShortcuts = false
    /// What an export wrote, to share or save elsewhere (iPadOS: a photo, a LUT, a preset, or a batch's folder).
    var exported: URL?
    /// Counts the times the selected mask was asked to be renamed: its name field then takes the keyboard.
    var renameMask = 0

    @ObservationIgnored private var frames: [String: Frame] = [:]
    @ObservationIgnored private var translations: [String: String] = [:]

    private init() {}

    /// The frame under `key`, made on first use and kept: views hold on to it.
    func frame(_ key: String) -> Frame {
        if let f = frames[key] { return f }
        let f = Frame()
        frames[key] = f
        return f
    }

    /// A command of `shell/src/app/command.rs`, with its JSON arguments (`NSNull()` for null).
    func cmd(_ name: String, _ args: [String: Any] = [:]) {
        let data = (try? JSONSerialization.data(withJSONObject: args)) ?? Data("{}".utf8)
        _ = rv_cmd(name, String(decoding: data, as: UTF8.self))
    }

    /// `text` in the interface's language, from the same catalogue as the GTK and Qt interfaces.
    func tr(_ text: String) -> String {
        if let t = translations[text] { return t }
        guard let p = rv_tr(text) else { return text }
        let t = String(cString: p)
        rv_free(p)
        translations[text] = t
        return t
    }

    func answer(_ id: Int, paths: [URL] = [], name: String = "", cancelled: Bool = false) {
        // A late answer (the Mac's save panel) leaves a newer request alone.
        if dialog?.id == id { dialog = nil }
        Access.keep(paths)
        cmd("dialogAnswer", ["id": id, "paths": paths.map(\.path), "name": name, "cancelled": cancelled])
    }

    /// Files from another app, the Finder or the Files app: photos to edit, and LUTs, copied into the LUT folder.
    func open(_ urls: [URL]) {
        let luts = urls.filter(LutImport.accepts)
        let photos = urls.filter { !LutImport.accepts($0) }
        if !photos.isEmpty {
            Access.keep(photos)
            cmd("rollAdd", ["paths": photos.map(\.path)])
        }
        if !luts.isEmpty { LutImport.add(luts) }
    }

    /// The filmstrip photos on screen, by id, in the strip and the grid: only those are read (`rollSeen`).
    @ObservationIgnored private var seenIn: [String: Set<Int>] = [:]

    @ObservationIgnored private var seenQueued = false

    /// Sent once per turn of the run loop: scrolling brings many cards in and out at once.
    func rollSeen(_ place: String, _ id: Int, _ on: Bool) {
        var ids = seenIn[place, default: []]
        guard on ? ids.insert(id).inserted : ids.remove(id) != nil else { return }
        seenIn[place] = ids
        guard !seenQueued else { return }
        seenQueued = true
        DispatchQueue.main.async { [self] in
            seenQueued = false
            cmd("rollSeen", ["ids": seenIn.values.reduce(into: Set<Int>()) { $0.formUnion($1) }.sorted()])
        }
    }

    func dismiss(_ toast: Toast) {
        toasts.removeAll { $0.id == toast.id }
    }

    func act(on toast: Toast) {
        cmd("toastAction", ["id": Int(toast.actionID)])
        dismiss(toast)
    }

    // MARK: - From Rust (all on the main thread, inside rv_start or rv_pump)

    fileprivate func publish(_ kind: String, _ text: String) {
        let doc = JSON.parse(text)
        switch kind {
        case "state": s.update(doc)
        case "constants":
            c = doc
            hueStrip = doc["hueStrip"].strings.map(Color.init(hex:))
            labelColours = Dictionary(doc["labels"].array.compactMap { l in l["colour"].string.map { (l["key"].key, Color(hex: $0)) } }) { a, _ in a }
        case "library": library = doc
        case "libraryPhotos": libraryPhotos = doc.array
        case "roll":
            roll = doc.array
            rollShown = roll.enumerated().filter { $0.element["shown"] != .bool(false) }.map { ($0.offset, $0.element) }
        case "written":
            #if os(iOS)
            // iPadOS: the export is in the app's folder; say so, and offer to share it.
            exported = doc.string.map { URL(filePath: $0) }
            #endif
        case "gallery":
            gallery = doc.array
            galleryShown = gallery.enumerated().filter { $0.element["shown"].bool }.map { ($0.offset, $0.element) }
        default: break
        }
    }

    func toast(_ text: String, _ action: String = "", _ id: Int32 = 0) {
        let t = Toast(text: text, action: action, actionID: id)
        toasts.append(t)
        // It comes and goes away from VoiceOver's cursor.
        AccessibilityNotification.Announcement(text).post()
        Task {
            try? await Task.sleep(for: .seconds(action.isEmpty ? 4 : 8))
            dismiss(t)
        }
    }

    fileprivate func ask(_ kind: String, _ options: String) {
        let o = JSON.parse(options)
        // One at a time: the editor has dropped the one still open.
        dialog = DialogRequest(id: o["id"].int ?? 0, kind: kind, options: o)
    }

    fileprivate func setImage(_ key: String, _ image: CGImage?) {
        frame(key).image = image
    }

    fileprivate func shrink(_ key: String) {
        let f = frame(key)
        f.image = f.image.flatMap { Pixels.scaled($0, by: 1.0 / 3) }
    }

    // MARK: - Start

    /// Starts the Rust editor (once), its data in the bundle's `share`.
    func start() {
        Access.restore()
        _ = rv_start(Self.callbacks(), Bundle.main.resourceURL?.appending(path: "share").path)
    }

    /// The callbacks Rust calls: built outside the main actor, as `wake` comes from Rust's threads; the
    /// others come on the main thread, inside `rv_start` or `rv_pump`.
    nonisolated private static func callbacks() -> RvCallbacks {
        RvCallbacks(
            ctx: nil,
            wake: { _ in DispatchQueue.main.async { rv_pump() } },
            publish: { _, kind, json in
                let (k, j) = (String(cString: kind!), String(cString: json!))
                MainActor.assumeIsolated { Engine.shared.publish(k, j) }
            },
            image: { _, key, pixels, len, w, h, half in
                let k = String(cString: key!)
                let image = Pixels.image(pixels!, len, Int(w), Int(h), half: half, opaque: k == "photo")
                MainActor.assumeIsolated { Engine.shared.setImage(k, image) }
            },
            drop_image: { _, key in
                let k = String(cString: key!)
                MainActor.assumeIsolated { Engine.shared.setImage(k, nil) }
            },
            shrink_image: { _, key in
                let k = String(cString: key!)
                MainActor.assumeIsolated { Engine.shared.shrink(k) }
            },
            toast: { _, text, action, id in
                let (t, a) = (String(cString: text!), String(cString: action!))
                MainActor.assumeIsolated { Engine.shared.toast(t, a, id) }
            },
            dialog: { _, kind, options in
                let (k, o) = (String(cString: kind!), String(cString: options!))
                MainActor.assumeIsolated { Engine.shared.ask(k, o) }
            }
        )
    }

    /// Writes pending edits now: the app goes to the background.
    func save() {
        cmd("save")
        rv_pump()
    }
    func shutdown() { rv_shutdown() }
}

/// `Engine.shared.tr`, for view code; with `args`, each `{}` filled in order (as Rust's `gettext!`).
@MainActor func tr(_ text: String, _ args: String...) -> String {
    guard !args.isEmpty else { return Engine.shared.tr(text) }
    var parts = Engine.shared.tr(text).components(separatedBy: "{}")
    guard parts.count > 1 else { return parts.joined(separator: "{}") }
    let head = parts.removeFirst()
    return zip(parts, args + Array(repeating: "", count: max(0, parts.count - args.count))).reduce(head) { $0 + $1.1 + $1.0 }
}

/// Frames from the editor's pixel buffers.
nonisolated enum Pixels {
    /// RGBA8 (sRGB) or RGBA16F (extended linear sRGB, HDR) pixels, copied. `opaque` skips the alpha: the
    /// photo draws faster without it.
    static func image(_ p: UnsafePointer<UInt8>, _ len: Int, _ w: Int, _ h: Int, half: Bool, opaque: Bool) -> CGImage? {
        guard w > 0, h > 0, let provider = CGDataProvider(data: Data(bytes: p, count: len) as CFData) else { return nil }
        if half {
            guard let space = CGColorSpace(name: CGColorSpace.extendedLinearSRGB) else { return nil }
            let info = CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue | CGBitmapInfo.floatComponents.rawValue | CGBitmapInfo.byteOrder16Little.rawValue)
            return CGImage(width: w, height: h, bitsPerComponent: 16, bitsPerPixel: 64, bytesPerRow: w * 8, space: space,
                           bitmapInfo: info, provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        }
        guard let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        let alpha: CGImageAlphaInfo = opaque ? .noneSkipLast : .last
        return CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4, space: space,
                       bitmapInfo: CGBitmapInfo(rawValue: alpha.rawValue), provider: provider, decode: nil,
                       shouldInterpolate: true, intent: .defaultIntent)
    }

    static func scaled(_ image: CGImage, by f: Double) -> CGImage? {
        let (w, h) = (max(1, Int(Double(image.width) * f)), max(1, Int(Double(image.height) * f)))
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.interpolationQuality = .medium
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
        return ctx.makeImage()
    }
}
