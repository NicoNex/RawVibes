import SwiftUI

/// The photo as graded, and everything done on it (`PhotoCanvas.qml`, `CanvasPointer.qml`, `MaskOverlay.qml`):
/// pinch to zoom, drag to pan (or paint a mask, or move the before/after split, or the crop), double tap for
/// 100%, tap to pick a grey. The editor works in the picture area's device pixels; `area` converts.
struct PhotoCanvas: View {
    @Environment(Engine.self) private var engine
    @Environment(\.displayScale) private var scale

    private let margin: CGFloat = 16

    private enum Mode { case pan, split, mask, crop, level }
    @State private var mode: Mode?
    @State private var last = CGPoint.zero
    /// How far the pointer went since the press; infinite once a pinch took over: no tap, no mask.
    @State private var travelled: CGFloat = 0
    /// The editor has heard of the press on the mask.
    @State private var maskHeld = false
    @State private var pinch: CGFloat = 1
    @State private var pinching = false
    @GestureState private var pinched = false
    @State private var start = CGPoint.zero
    @State private var pointer: CGPoint?
    @State private var level: (CGPoint, CGPoint)?
    @State private var lastTap: (Date, CGPoint)?

    @Environment(\.trailingInset) private var inset
    private var s: Doc { engine.s }

    var body: some View {
        GeometryReader { g in
            // The editor fits, zooms and pans in the area clear of the floating tools; zoomed in, it
            // draws the photo on under them too. `photoRect` places the frame under the zoom asked for,
            // ahead of the frame made for it: a pinch or a drag moves the photo at once, as Photos does.
            let area = CGRect(x: margin, y: margin, width: max(1, g.size.width - 2 * margin - inset), height: max(1, g.size.height - 2 * margin))
            let photo = engine.frame("photo")
            let r = s["photoRect"].doubles.map { CGFloat($0) / scale }
            let shown = r.count == 4 ? CGRect(x: area.minX + r[0], y: area.minY + r[1], width: r[2], height: r[3]) : Self.fit(photo.image, in: area)
            // Zoomed, the whole photo lies under the view: a pinch or a drag uncovers it, not the background.
            let b = s["baseRect"].doubles.map { CGFloat($0) / scale }
            ZStack {
                background
                if s["canvas"].string == "image" {
                    ZStack {
                        if b.count == 4 {
                            FrameImage(frame: engine.frame("base"))
                                .frame(width: b[2], height: b[3])
                                .position(x: area.minX + b[0] + b[2] / 2, y: area.minY + b[1] + b[3] / 2)
                        }
                        FrameImage(frame: photo)
                            .frame(width: shown.width, height: shown.height)
                            .position(x: shown.midX, y: shown.midY)
                        if showsHdr, let hdr = engine.frame("hdr").image {
                            HdrLayer(image: hdr)
                                .allowsHitTesting(false)
                                .frame(width: shown.width, height: shown.height)
                                .position(x: shown.midX, y: shown.midY)
                        }
                    }
                    // Kept to where the photo lies at rest (the area, run on under the floating tools): moved
                    // or scaled ahead of its frame, it spilled into the margins until that frame came.
                    .mask(alignment: .topLeading) {
                        Rectangle()
                            .frame(width: area.width + (inset > 0 ? inset + margin : 0), height: area.height)
                            .offset(x: area.minX, y: area.minY)
                    }
                    Overlay(compare: s["compare"].bool, split: s["split"].double ?? 0.5, crop: s["crop"],
                            masks: s["tab"].string == "masks" ? s["masks"] : .null, shown: shown, margin: margin,
                            scale: scale, pointer: pointer, drawing: mode == .mask, level: level)
                } else {
                    EmptyCanvas(loading: s["canvas"].string == "loading").padding(.trailing, inset)
                }
            }
            .contentShape(.rect)
            .gesture(drag(shown: shown))
            .simultaneousGesture(magnify)
            .onContinuousHover(perform: hover)
            .onChange(of: area.size, initial: true) { report(area.size) }
            .onChange(of: scale) { report(area.size) }
            #if os(macOS)
            .background { ScrollCatcher(area: area, scale: scale) }
            .pointerStyle(cursor)
            // The brush draws its own.
            .pointerVisibility(tools && s["masks"]["cursor"].string == "none" ? .hidden : .automatic)
            #endif
            .dropDestination(for: URL.self) { urls, _ in
                engine.open(urls)
                return true
            }
        }
        .overlay(alignment: .top) { if s["overlay"].bool && s["canvas"].string == "image" { ClippingLegend().padding(.top, 12).padding(.trailing, inset) } }
        .onChange(of: s["hdrPreview"].bool, initial: true) { tellHdr() }
        #if os(macOS)
        // Another screen, or HDR switched on or off in System Settings.
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didChangeScreenParametersNotification)) { _ in tellHdr() }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didChangeScreenNotification)) { n in
            if (n.object as? NSWindow) == ScrollCatcher.View.shown?.window { tellHdr() }
        }
        #endif
        .clipped()
        .sensoryFeedback(.alignment, trigger: stops) { old, new in !new.isSubset(of: old) }
        .onChange(of: pinched) { if !pinched { endPinch() } }
    }

    private enum Stop { case middle, left, top, right, bottom, fit, actual }

    /// What a hand on the photo feels itself reach: the middle of the before/after split, the photo's edges while
    /// cropping, the whole photo and 100% while zooming.
    private var stops: Set<Stop> {
        var at = Set<Stop>()
        if mode == .split, abs((s["split"].double ?? 0) - 0.5) < 0.005 { at.insert(.middle) }
        let r = s["crop"]["rect"].doubles
        if mode == .crop, r.count == 4 {
            if r[0] < 1e-4 { at.insert(.left) }
            if r[1] < 1e-4 { at.insert(.top) }
            if r[0] + r[2] > 1 - 1e-4 { at.insert(.right) }
            if r[1] + r[3] > 1 - 1e-4 { at.insert(.bottom) }
        }
        if !s["zoomed"].bool { at.insert(.fit) } else if s["zoomPercent"].int == 100 { at.insert(.actual) }
        return at
    }

    private var background: Color { Color.preview(s["prefs"]["background"].string) }

    /// The HDR rendition over the SDR photo: only while nothing else is drawn on it.
    private var showsHdr: Bool {
        s["hdrPreview"].bool && !s["crop"]["editing"].bool && !s["compare"].bool && s["tab"].string != "masks"
    }

    /// Where an image of `image`'s aspect is drawn, fitted in `area`.
    static func fit(_ image: CGImage?, in area: CGRect) -> CGRect {
        guard let image, image.width > 0, image.height > 0 else { return area }
        let (iw, ih) = (CGFloat(image.width), CGFloat(image.height))
        let f = min(area.width / iw, area.height / ih)
        let (w, h) = (iw * f, ih * f)
        return CGRect(x: area.midX - w / 2, y: area.midY - h / 2, width: w, height: h)
    }

    /// A point of the view in the picture area's device pixels.
    private func px(_ p: CGPoint) -> [String: Any] {
        ["x": (p.x - margin) * scale, "y": (p.y - margin) * scale]
    }

    private func report(_ size: CGSize) {
        // Room past the right edge only where the tools float: elsewhere the margin stays even.
        let past = inset > 0 ? (inset + margin) * scale : 0
        engine.cmd("canvasSize", ["w": max(1, size.width * scale), "h": max(1, size.height * scale), "past": past])
    }

    /// Whether this screen shows HDR (EDR): the editor then renders an extended-range frame, SDR white at 1.
    private func tellHdr() {
        #if os(macOS)
        // The editor's own screen: Settings or the shortcuts may be the key or main window, on another one.
        let screen = (ScrollCatcher.View.shown?.window ?? NSApp.mainWindow)?.screen ?? NSScreen.main
        let headroom = screen?.maximumPotentialExtendedDynamicRangeColorComponentValue ?? 1
        #else
        let screen = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.screen }.first
        let headroom = screen?.potentialEDRHeadroom ?? 1
        #endif
        engine.cmd("hdrWhite", ["hdr": headroom > 1, "v": 1, "pq": false])
    }

    // MARK: - Pointer

    private var tools: Bool { !s["masks"]["canvas"].isNull && s["tab"].string == "masks" }

    #if os(macOS)
    /// What a press does here: pick, draw, move or pan.
    private var cursor: PointerStyle? {
        if s["crop"]["editing"].bool { return s["crop"]["levelling"].bool ? .rectSelection : nil }
        if tools {
            switch s["masks"]["cursor"].string {
            case "crosshair": return .rectSelection
            case "move", "grab": return mode == .mask ? .grabActive : .grabIdle
            case "pointer": return .link
            default: break
            }
        }
        if s["picker"].bool { return .rectSelection }
        return s["zoomed"].bool ? (mode == nil ? .grabIdle : .grabActive) : nil
    }
    #endif

    private func drag(shown: CGRect) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .local)
            .onChanged { v in
                // A drag the system cancelled never ended: another start is another press.
                if mode == nil || v.startLocation != start { press(v.startLocation, shown: shown) }
                let p = v.location
                // Followed through a pinch: the finger left on the photo then goes on from where it is.
                guard !pinching else { return last = p }
                travelled += abs(p.x - last.x) + abs(p.y - last.y)
                defer { last = p }
                switch mode {
                case .crop:
                    engine.cmd("cropDrag", ["dx": (p.x - v.startLocation.x) / shown.width, "dy": (p.y - v.startLocation.y) / shown.height])
                case .level:
                    level = (v.startLocation, p)
                case .split:
                    split(at: p, shown)
                case .mask:
                    pointer = p
                    // Not at the touch: it may be the first finger of a pinch, which would leave a dab or a shape.
                    guard travelled > 4, travelled.isFinite else { return }
                    if !maskHeld { maskPress(v.startLocation) }
                    var a = px(p)
                    a["snap"] = Self.held("shift")
                    engine.cmd("maskMove", a)
                    // As the Qt canvas: a pan too, which the editor drops while a shape is being dragged.
                    fallthrough
                case .pan, nil:
                    engine.cmd("zoom", ["cmd": "pan", "dx": (p.x - last.x) * scale, "dy": (p.y - last.y) * scale, "button": 1])
                }
            }
            .onEnded { v in
                switch mode {
                case .mask where travelled.isFinite:
                    if !maskHeld { maskPress(v.startLocation) }
                    maskRelease(v.location)
                case .level:
                    if let (a, b) = level { engine.cmd("cropLevel", ["dx": b.x - a.x, "dy": b.y - a.y]) }
                    level = nil
                default: break
                }
                if travelled <= 4 && mode != .crop && mode != .level { tap(v.location) }
                mode = nil
            }
    }

    private func press(_ p: CGPoint, shown: CGRect) {
        if maskHeld { maskRelease(last) }
        (start, last, level) = (p, p, nil)
        travelled = 0
        if s["crop"]["editing"].bool {
            mode = s["crop"]["levelling"].bool ? .level : .crop
            if mode == .crop {
                engine.cmd("cropPress", ["x": (p.x - shown.minX) / shown.width, "y": (p.y - shown.minY) / shown.height,
                                         "tx": 16 / shown.width, "ty": 16 / shown.height])
            }
        } else if tools {
            mode = .mask
            pointer = p
        } else if s["compare"].bool {
            mode = .split
            split(at: p, shown)
        } else {
            mode = .pan
        }
    }

    private func maskPress(_ p: CGPoint) {
        maskHeld = true
        var a = px(p)
        a["tol"] = 12 * scale
        a["erase"] = Self.held("option")
        engine.cmd("maskPress", a)
    }

    private func maskRelease(_ p: CGPoint) {
        maskHeld = false
        var a = px(p)
        a["tol"] = 4 * scale
        engine.cmd("maskRelease", a)
    }

    /// A tap picks (a grey, a colour); two quick ones toggle 100%.
    private func tap(_ p: CGPoint) {
        if let (t, at) = lastTap, Date.now.timeIntervalSince(t) < 0.35, hypot(at.x - p.x, at.y - p.y) < 30 {
            var a = px(p)
            a["cmd"] = "toggle"
            withAnimation(.smooth) { engine.cmd("zoom", a) }
            lastTap = nil
        } else {
            engine.cmd("canvasClick", px(p))
            lastTap = (.now, p)
        }
    }

    private var magnify: some Gesture {
        MagnifyGesture()
            .updating($pinched) { _, on, _ in on = true }
            .onChanged { v in
                pinching = true
                travelled = .infinity
                // A stroke already begun ends where it got to.
                if maskHeld { maskRelease(last) }
                let r = v.magnification / pinch
                pinch = v.magnification
                guard r > 0, abs(r - 1) > 0.001 else { return }
                var a = px(v.startLocation)
                a["cmd"] = "scroll"
                // The editor's scale is photo pixels per screen pixel: spreading the fingers makes it smaller.
                a["dy"] = -2 * log2(r)
                engine.cmd("zoom", a)
            }
            .onEnded { _ in endPinch() }
    }

    /// Also when the system cancels one, which does not end (`pinched`).
    private func endPinch() {
        pinch = 1
        pinching = false
    }

    /// The before/after line to `p`.
    private func split(at p: CGPoint, _ shown: CGRect) {
        engine.cmd("split", ["x": min(1, max(0, (p.x - shown.minX) / shown.width))])
    }

    private func hover(_ phase: HoverPhase) {
        switch phase {
        case .active(let p):
            guard tools else { return }
            pointer = p
            guard mode == nil else { return }
            var a = px(p)
            a["tol"] = 12 * scale
            engine.cmd("maskHover", a)
        case .ended:
            if mode == nil { pointer = nil }
        }
    }

    /// A modifier key held (the Mac's Alt erases, Shift snaps); none on iPad.
    private static func held(_ key: String) -> Bool {
        #if os(macOS)
        NSEvent.modifierFlags.contains(key == "shift" ? .shift : .option)
        #else
        false
        #endif
    }
}

/// What is drawn over the photo: the before/after line, the crop, the masks' lines and handles, the brush.
private struct Overlay: View {
    let compare: Bool
    let split: Double
    let crop: JSON
    /// The Masks tab's state, null on other tabs.
    let masks: JSON
    let shown: CGRect
    let margin: CGFloat
    let scale: CGFloat
    let pointer: CGPoint?
    let drawing: Bool
    let level: (CGPoint, CGPoint)?

    var body: some View {
        Canvas { ctx, _ in
            if compare { drawSplit(ctx) }
            if crop["editing"].bool { drawCrop(ctx) }
            if let (a, b) = level {
                var p = Path()
                p.move(to: a)
                p.addLine(to: b)
                ctx.stroke(p, with: .color(.accentColor), lineWidth: 2)
            }
            #if os(macOS)
            let show = pointer != nil || drawing
            #else
            let show = true
            #endif
            if !masks.isNull, show { drawMasks(ctx) }
        }
        #if os(iOS)
        // Redrawn on every touch move, iPadOS shows the canvas blank for a frame now and then: one flattened layer does not.
        .drawingGroup()
        #endif
        .allowsHitTesting(false)
    }

    private func view(_ p: JSON) -> CGPoint {
        CGPoint(x: (p[0].double ?? 0) / scale + margin, y: (p[1].double ?? 0) / scale + margin)
    }

    private func drawSplit(_ ctx: GraphicsContext) {
        let x = shown.minX + split * shown.width
        ctx.fill(Path(CGRect(x: x - 1, y: shown.minY, width: 2, height: shown.height)), with: .color(.white.opacity(0.9)))
        let knob = CGRect(x: x - 14, y: shown.midY - 14, width: 28, height: 28)
        ctx.fill(Path(ellipseIn: knob), with: .color(.black.opacity(0.6)))
        ctx.stroke(Path(ellipseIn: knob), with: .color(.white), lineWidth: 1.5)
        ctx.draw(Text(Image(systemName: "arrow.left.and.right")).font(.caption.bold()).foregroundStyle(.white), at: CGPoint(x: x, y: shown.midY))
    }

    private func drawCrop(_ ctx: GraphicsContext) {
        let r = crop["rect"]
        let box = CGRect(x: shown.minX + (r[0].double ?? 0) * shown.width, y: shown.minY + (r[1].double ?? 0) * shown.height,
                         width: (r[2].double ?? 1) * shown.width, height: (r[3].double ?? 1) * shown.height)
        var dim = Path(shown)
        dim.addRect(box)
        ctx.fill(dim, with: .color(.black.opacity(0.55)), style: FillStyle(eoFill: true))
        var thirds = Path()
        for t in [1.0 / 3, 2.0 / 3] {
            thirds.move(to: CGPoint(x: box.minX + box.width * t, y: box.minY))
            thirds.addLine(to: CGPoint(x: box.minX + box.width * t, y: box.maxY))
            thirds.move(to: CGPoint(x: box.minX, y: box.minY + box.height * t))
            thirds.addLine(to: CGPoint(x: box.maxX, y: box.minY + box.height * t))
        }
        ctx.stroke(thirds, with: .color(.white.opacity(0.45)), lineWidth: 1)
        ctx.stroke(Path(box), with: .color(.white.opacity(0.95)), lineWidth: 1.5)
        // Corner and edge handles, large enough for a finger to see where to grab.
        for (fx, fy) in [(0.0, 0.0), (0.5, 0), (1, 0), (0, 0.5), (1, 0.5), (0, 1), (0.5, 1), (1, 1)] {
            let c = CGPoint(x: box.minX + box.width * fx, y: box.minY + box.height * fy)
            let h = CGRect(x: c.x - 6, y: c.y - 6, width: 12, height: 12)
            ctx.fill(Path(roundedRect: h, cornerRadius: 3), with: .color(.white))
            ctx.stroke(Path(roundedRect: h, cornerRadius: 3), with: .color(.black.opacity(0.5)), lineWidth: 1)
        }
    }

    private func drawMasks(_ ctx: GraphicsContext) {
        let t = masks["canvas"]
        guard !t.isNull else { return }
        // A light line on a dark one: seen on any photo.
        for line in t["lines"].array {
            var p = Path()
            p.addLines(line["points"].array.map(view))
            ctx.stroke(p, with: .color(.black.opacity(0.45)), lineWidth: 3.5)
            ctx.stroke(p, with: .color(.white.opacity(0.95)),
                       style: StrokeStyle(lineWidth: 1.5, dash: line["dashed"].bool ? [3.5, 2.5] : []))
        }
        for pin in t["pins"].array {
            dot(ctx, view(pin["at"]), 12, pin["on"].bool ? Color(white: 0.85) : Color(white: 0.45))
        }
        for grip in t["grips"].array {
            let move = grip["move"].bool
            dot(ctx, view(grip["at"]), move ? 16 : 13, move ? .accentColor : .white)
        }
        if let r = t["brush"].double, let p = pointer {
            let b = masks["brush"]
            ring(ctx, p, r / scale, dashed: false)
            let feather = b["feather"].double ?? 0
            if feather > 0 { ring(ctx, p, r / scale * (1 - feather / 100), dashed: true) }
            if b["follow"].bool { ring(ctx, p, 8, dashed: false) }
            var sign = Path(CGRect(x: p.x - 5, y: p.y - 1.5, width: 10, height: 3))
            if !b["erase"].bool { sign.addRect(CGRect(x: p.x - 1.5, y: p.y - 5, width: 3, height: 10)) }
            ctx.fill(sign, with: .color(.white))
        }
    }

    private func dot(_ ctx: GraphicsContext, _ c: CGPoint, _ d: CGFloat, _ color: Color) {
        let r = CGRect(x: c.x - d / 2, y: c.y - d / 2, width: d, height: d)
        ctx.fill(Path(ellipseIn: r), with: .color(color))
        ctx.stroke(Path(ellipseIn: r), with: .color(.black.opacity(0.6)), lineWidth: 1.5)
    }

    private func ring(_ ctx: GraphicsContext, _ c: CGPoint, _ r: CGFloat, dashed: Bool) {
        let p = Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r))
        ctx.stroke(p, with: .color(.black.opacity(0.45)), lineWidth: 3.5)
        ctx.stroke(p, with: .color(.white.opacity(0.95)), style: StrokeStyle(lineWidth: 1.5, dash: dashed ? [3.5, 2.5] : []))
    }
}

private struct EmptyCanvas: View {
    @Environment(Engine.self) private var engine
    let loading: Bool

    var body: some View {
        if loading {
            ProgressView().controlSize(.large)
        } else {
            VStack(spacing: 14) {
                Image(systemName: "photo.badge.plus").font(.system(size: 54, weight: .light)).foregroundStyle(.secondary)
                Text(tr("Open a photo")).font(.title2.bold())
                Text(tr("Drop camera RAWs, JPEGs, TIFFs or PNGs here, or choose files. Open several to edit them together.\nEvery grade can also be exported as a .cube LUT."))
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: 460)
                Button(tr("Open Photo…"), systemImage: "folder") { engine.cmd("open") }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
            }
            .padding(30)
        }
    }
}

/// Zoom, in the bar under the photo.
struct ZoomBar: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        HStack(spacing: 2) {
            button(tr("Zoom out"), "minus.magnifyingglass", "out")
            Text("\(engine.s["zoomPercent"].int ?? 0)%")
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
                .frame(minWidth: 48)
                .contentTransition(.numericText())
            button(tr("Zoom in"), "plus.magnifyingglass", "in")
            Divider().frame(height: 16).padding(.horizontal, 4)
            button(tr("Zoom to fit"), "arrow.up.left.and.down.right.magnifyingglass", "fit")
            button(tr("Actual size"), "1.magnifyingglass", "actual")
        }
        .animation(.snappy, value: engine.s["zoomPercent"].int)
    }

    private func button(_ title: String, _ icon: String, _ cmd: String) -> some View {
        IconButton(title, systemImage: icon) { engine.cmd("zoom", ["cmd": cmd]) }
            .buttonStyle(.borderless)
            .frame(width: hitSide(30), height: hitSide(28))
    }
}

/// What the clipping stripes mean, while they show.
private struct ClippingLegend: View {
    var body: some View {
        HStack(spacing: 14) {
            item("#ff2929", tr("Clipped highlights"))
            item("#2e6bff", tr("Crushed blacks"))
            item("#ffdb1a", tr("Out of gamut"))
        }
        .font(.caption)
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .glassEffect(.regular, in: .capsule)
    }

    private func item(_ hex: String, _ text: String) -> some View {
        HStack(spacing: 6) {
            RoundedRectangle(cornerRadius: 2).fill(Color(hex: hex)).frame(width: 10, height: 10)
            Text(text)
        }
    }
}

#if os(macOS)
/// The Mac's scroll wheel zooms at the pointer; a trackpad's two-finger scroll pans (pinch zooms, as on iPad), and so
/// does a drag with the middle button. While a mask is painted, Ctrl and the wheel size the brush, Shift its feather.
private struct ScrollCatcher: NSViewRepresentable {
    let area: CGRect
    let scale: CGFloat

    func makeNSView(context: Context) -> View { View() }
    func updateNSView(_ view: View, context: Context) {
        view.area = area
        view.scale = scale
    }

    final class View: NSView {
        var area = CGRect.zero
        var scale: CGFloat = 2
        override var isFlipped: Bool { true }
        /// The one on screen: it knows the editor's window.
        static weak var shown: View?
        override func viewDidMoveToWindow() { if window != nil { Self.shown = self } }

        /// Taken here, for the drag to follow.
        override func otherMouseDown(with e: NSEvent) { if e.buttonNumber != 2 { super.otherMouseDown(with: e) } }
        override func otherMouseDragged(with e: NSEvent) {
            guard e.buttonNumber == 2 else { return super.otherMouseDragged(with: e) }
            Engine.shared.cmd("zoom", ["cmd": "pan", "dx": e.deltaX * scale, "dy": e.deltaY * scale, "button": 2])
        }

        /// Whether the wheel was the brush's.
        private func brush(_ e: NSEvent) -> Bool {
            let (s, masks) = (Engine.shared.s, Engine.shared.s["masks"])
            let size = e.modifierFlags.contains(.control)
            guard size || e.modifierFlags.contains(.shift), s["tab"].string == "masks", masks["painting"].bool, !masks["canvas"].isNull else { return false }
            // With Shift the Mac turns a wheel sideways.
            let turned = e.scrollingDeltaY != 0 ? e.scrollingDeltaY : e.scrollingDeltaX
            let d = e.hasPreciseScrollingDeltas ? turned / 20 : turned
            guard d != 0 else { return true }
            let (key, by) = size ? ("size", 4.0) : ("feather", 5.0)
            let v = (masks["brush"][key].double ?? 0) + by * d
            Engine.shared.cmd("mask", ["edit": ["Brush": size ? ["Size", v] : ["Feather", min(100, max(0, v))]]])
            return true
        }

        override func scrollWheel(with e: NSEvent) {
            if brush(e) { return }
            let p = convert(e.locationInWindow, from: nil)
            if e.hasPreciseScrollingDeltas {
                Engine.shared.cmd("zoom", ["cmd": "pan", "dx": e.scrollingDeltaX * scale, "dy": e.scrollingDeltaY * scale, "button": 2])
            } else if e.deltaY != 0 {
                Engine.shared.cmd("zoom", ["cmd": "scroll", "dy": -e.deltaY, "x": (p.x - area.minX) * scale, "y": (p.y - area.minY) * scale])
            }
        }
    }
}
#endif
