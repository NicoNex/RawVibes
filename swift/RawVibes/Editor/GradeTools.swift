import SwiftUI

/// The Grade tab (`GradePage.qml`): the looks to grade under, the reference match, then the grading tools.
/// All of it goes into the exported LUT.
struct GradePage: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        Caption(tr("In the exported LUT")).padding(.leading, 4)
        Text(markup(tr("Exported LUT input: <b>{}</b>. <a href=\"photo\">Change in Photo</a>", engine.s["profileName"].key)))
            .font(.caption).foregroundStyle(.secondary)
            .environment(\.openURL, OpenURLAction { _ in engine.cmd("tab", ["tab": "photo"]); return .handled })
            .padding(.leading, 4)
        PhaseLabel(text: tr("Look"))
        ToolSection(tr("LUTs"), eye: "looks") { Looks() }
        PhaseLabel(text: tr("Balance"))
        ToolSection(tr("Reference match"), eye: "g:Match", open: false) { MatchPanel() }
        GradeTools()
    }
}

/// The grading tools (`GradeTools.qml`): the grade's on the Grade tab, the selected mask's on the Masks
/// tab (the editor publishes the values of the one shown); a mask's have no eyes.
struct GradeTools: View {
    @Environment(Engine.self) private var engine
    var mask = false

    private func eye(_ key: String) -> String { mask ? "" : key }
    private static let filmSat = ["#8a8580", "#b34a3c", "#5a1f2a"].map(Color.init(hex:))
    private static let skinHues = ["#c98a86", "#c79a72", "#bfa468"].map(Color.init(hex:))
    private static let filmDensity = ["#d9774f", "#7a2c22"].map(Color.init(hex:))

    var body: some View {
        let mono = engine.s["mixerMono"].bool
        // The colour tools come after the conversion, and act on nothing but colour.
        let grey = engine.s["grey"].bool
        ToolSection(tr("Warmth"), eye: eye("g:WhiteBalance")) {
            ParamSlider(tr("Temperature"), "temperature", track: Color.temperatureTrack)
            ParamSlider(tr("Tint"), "tint", track: Color.tintTrack)
        }
        PhaseLabel(text: tr("Primaries"))
        ToolSection(tr("Tone"), eye: eye("g:Tone")) {
            ParamSlider(tr("Exposure"), "exposure", range: -3...3, decimals: 2, unit: " EV")
            ParamSlider(tr("Contrast"), "contrast")
            ParamSlider(tr("Highlights"), "highlights")
            ParamSlider(tr("Shadows"), "shadows")
            ParamSlider(tr("Whites"), "whites")
            ParamSlider(tr("Blacks"), "blacks")
        }
        ToolSection(tr("Curves"), eye: eye("g:Curves")) {
            CurveEditor(first: 0, last: 3, names: ["Luma", tr("Red"), tr("Green"), tr("Blue")],
                        hint: tr("Click to add a point, double-click or right-click to remove it"))
        }
        ToolSection(tr("Primary colour wheels"), eye: eye("g:Wheels")) {
            let names = [tr("Shadows"), tr("Midtones"), tr("Highlights"), tr("Global")]
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)], spacing: 14) {
                ForEach(0..<4, id: \.self) { i in
                    let w = engine.s["wheels"][i]
                    VStack(spacing: 6) {
                        Text(names[i]).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                        ColorWheel(name: names[i], x: w["x"].double ?? 0, y: w["y"].double ?? 0) { x, y in
                            engine.cmd("wheel", ["i": i, "x": x, "y": y])
                        }
                        .frame(maxWidth: 160)
                        ValueSlider(label: "Luma", value: w["luma"].double ?? 0) { engine.cmd("wheelLuma", ["i": i, "v": $0]) }
                    }
                }
            }
            Caption(tr("Drag a wheel's centre towards a colour to tint that range, away from it to remove it; Luma brightens or darkens it. Global moves the whole image. Double-click a wheel to reset it. For colourists: Shadows is lift, Midtones gamma, Highlights gain, Global offset."))
        }
        if !mask {
            // One part of the grade with the mixer, and so one eye: on the section of the two that acts.
            ToolSection(tr("Black & white"), eye: mono ? "g:Mixer" : "") { BlackAndWhite() }
        }
        ToolSection(tr("Colour"), eye: eye("g:Color"), available: !grey) {
            ParamSlider(tr("Saturation"), "saturation")
            ParamSlider(tr("Vibrance"), "vibrance")
            ParamSlider(tr("Hue"), "hue", range: -180...180)
            ParamSlider(tr("Shadow saturation"), "sat_shadows")
            ParamSlider(tr("Highlight saturation"), "sat_highlights")
        }
        PhaseLabel(text: tr("Secondaries"))
        ToolSection(tr("Selective colour"), eye: eye("g:Selective"), available: !grey) { Selective() }
        ToolSection(tr("Hue curves"), eye: eye("g:HueCurves"), open: false, available: !grey) {
            CurveEditor(first: 4, last: 6, names: [tr("Hue vs Hue"), tr("Hue vs Sat"), tr("Lum vs Sat")],
                        hint: tr("The middle line is no change. Pull a hue up or down to shift it, saturate or desaturate it; Lum vs Sat works by brightness."))
        }
        ToolSection(tr("Skin protection"), eye: eye("g:Skin"), available: !grey) {
            let amount: ClosedRange<Double> = mask ? -100...100 : 0...100
            ParamSlider(tr("Protection"), "skin", range: amount)
            ParamSlider(tr("Evenness"), "skin_even", range: amount)
            if !mask {
                // Which hues are skin is the photo's.
                ParamSlider(tr("Skin hue"), "skin_hue", track: Self.skinHues)
                ParamSlider(tr("Hue range"), "skin_range")
            }
            SwitchRow(title: tr("Show the skin found"), subtitle: tr("All else turns grey"), on: engine.s["skinShow"].bool) {
                engine.cmd("skinShow", ["on": $0])
            }
            if mask {
                Caption(tr("Added to the photo's own: below zero, the colour changes reach the skin here."))
            } else {
                Caption(tr("Skin keeps the colour that warmth and tone give it, while the rest of the grade, the reference match and the LUTs change all around it. Evenness brings its reds and yellows together."))
                Caption(tr("Wood and sand can share skin's hues: to leave them out, protect an AI mask of the skin instead. All it finds counts as skin, even under coloured light."))
            }
        }
        PhaseLabel(text: tr("Finishing"))
        ToolSection(tr("Film colour"), eye: eye("g:Film")) {
            Group {
                ParamSlider(tr("Subtractive saturation"), "film_sat", track: Self.filmSat)
                ParamSlider(tr("Colour density"), "film_density", range: 0...100, track: Self.filmDensity)
            }
            .disabled(grey)
            Caption(tr("Film makes colour by adding dye, so richer colours are also deeper. Subtractive saturation saturates the way dye does; density deepens saturated colours. Greys are untouched."))
            ParamSlider(tr("Soft light"), "soft_light", range: 0...100)
            Caption(tr("Soft light deepens shadows and lifts highlights, as RawTherapee's; 30 is its default."))
        }
        // A mask's mix still acts with black & white switched off by its eye.
        ToolSection(tr("Channel mixer"), eye: mono ? "" : eye("g:Mixer"), open: false, available: mask ? !grey : !mono) { Mixer(mask: mask) }
    }
}

/// A grade parameter's slider (`set`): it reads its own value, so a tick redraws the sliders, not the whole page.
struct ParamSlider: View {
    @Environment(Engine.self) private var engine
    let label: String
    let key: String
    var range: ClosedRange<Double> = -100...100
    var decimals = 0
    var unit = ""
    var track: [Color] = []

    init(_ label: String, _ key: String, range: ClosedRange<Double> = -100...100, decimals: Int = 0, unit: String = "", track: [Color] = []) {
        (self.label, self.key, self.range, self.decimals, self.unit, self.track) = (label, key, range, decimals, unit, track)
    }

    var body: some View {
        ValueSlider(label: label, value: engine.s["params"][key].double ?? 0, range: range, decimals: decimals, unit: unit, track: track) {
            engine.cmd("set", ["key": key, "v": $0])
        }
    }
}

/// One colour of a row to pick from, ringed while picked; its share of the row takes the tap.
private struct Swatch: View {
    let name: String
    let hex: String
    let on: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Circle()
                .fill(Color(hex: hex))
                .frame(width: 26, height: 26)
                .overlay { Circle().strokeBorder(.primary, lineWidth: on ? 2.5 : 0).padding(-4) }
                .frame(maxWidth: .infinity, minHeight: hitSide(36))
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(name)
        .accessibilityLabel(name)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The eight hue bands: pick one, then its hue, saturation and luminance.
private struct Selective: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let band = engine.s["band"].int ?? 0
        let bands = engine.c["bands"]
        HStack(spacing: 0) {
            ForEach(0..<8, id: \.self) { i in
                Swatch(name: engine.c["bandNames"][i].string ?? "", hex: bands[i]["swatch"].string ?? "#888888", on: i == band) {
                    engine.cmd("band", ["i": i])
                }
            }
        }
        .animation(.snappy, value: band)
        .sensoryFeedback(.tick, trigger: band)
        Text(engine.c["bandNames"][band].string ?? "").font(.caption.weight(.semibold)).foregroundStyle(.secondary).frame(maxWidth: .infinity)
        let hue = engine.s["hue"]
        ForEach(Array([(tr("Hue"), "hue"), (tr("Saturation"), "sat"), (tr("Luminance"), "lum")].enumerated()), id: \.offset) { k, row in
            ValueSlider(label: row.0, value: hue[k].double ?? 0, track: bands[band][row.1].strings.map(Color.init(hex:))) {
                engine.cmd("hue", ["k": k, "v": $0])
            }
        }
    }
}

/// Hue/chroma disc (`ColorWheel.qml`): (x, y) in the unit disc, y up; drag towards a colour, double tap to reset.
struct ColorWheel: View {
    private static let hues = stride(from: 1.0, through: 0, by: -1.0 / 24).map { Color(hue: $0, saturation: 0.75, brightness: 0.85) }
    let name: String
    let x: Double
    let y: Double
    let moved: (Double, Double) -> Void
    @State private var dragging: CGPoint?
    @State private var tap = DoubleTap()

    var body: some View {
        GeometryReader { g in
            let r = min(g.size.width, g.size.height) / 2 - 4
            let c = CGPoint(x: g.size.width / 2, y: g.size.height / 2)
            let at = dragging ?? CGPoint(x: x, y: y)
            ZStack {
                // Hue counter-clockwise from +x, as the shader's `wheel()`: the gradient runs clockwise, so reversed.
                Circle().fill(AngularGradient(colors: Self.hues, center: .center))
                Circle().fill(RadialGradient(colors: [Color(white: 0.5), Color(white: 0.5, opacity: 0)], center: .center, startRadius: 0, endRadius: r))
                Circle().strokeBorder(.black.opacity(0.35), lineWidth: 1)
                Circle()
                    .fill(.white)
                    .stroke(.black.opacity(0.7), lineWidth: 1.5)
                    .frame(width: dragging != nil ? 18 : 14, height: dragging != nil ? 18 : 14)
                    .shadow(radius: 2)
                    .position(x: r + at.x * r, y: r - at.y * r)  // in the 2r × 2r ZStack
            }
            .frame(width: 2 * r, height: 2 * r)
            .position(c)
            .contentShape(.circle)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { v in
                        var ux = (v.location.x - c.x) / r, uy = (c.y - v.location.y) / r
                        let len = hypot(ux, uy)
                        if len > 1 { ux /= len; uy /= len }
                        let p = CGPoint(x: (ux * 1000).rounded() / 1000, y: (uy * 1000).rounded() / 1000)
                        guard p != dragging else { return }
                        dragging = p
                        moved(p.x, p.y)
                    }
                    .onEnded { v in
                        dragging = nil
                        if tap.ended(v) { moved(0, 0) }
                    }
            )
        }
        // Felt at the centre, which is no colour, and at the rim.
        .sensoryFeedback(.alignment, trigger: dragging.map { hypot($0.x, $0.y) }.map { $0 < 0.03 || $0 > 0.999 } ?? false) { _, there in there }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityElement()
        .accessibilityLabel(name)
        .accessibilityAction(named: tr("Reset")) { moved(0, 0) }
        .accessibilityValue("\(Int(hypot(x, y) * 100))%")
    }
}

/// Curves of channels `first`...`last` (`CurveEditor.qml`): tap the curve to add a point, drag it, double tap to remove
/// it. Endpoints only move up and down; on the periodic hue curves both ends move together.
struct CurveEditor: View {
    @Environment(Engine.self) private var engine
    let first: Int
    let last: Int
    let names: [String]
    let hint: String
    @State private var active: Int?
    /// The points while a finger moves one: drawn at once, sent with every move.
    @State private var pts: [[Double]]?
    @State private var dragged: Int?
    @GestureState private var held = false
    @State private var origin = CGPoint.zero
    @State private var tap = DoubleTap()

    private let pad: CGFloat = 10
    private static let rgb = ["#ebebeb", "#f0544f", "#5cd16b", "#5c8ffa"].map(Color.init(hex:))

    private var ch: Int { active ?? first }
    private func neutral(_ ch: Int) -> [[Double]] {
        let n = engine.c["curveNeutral"][ch].array.map(\.doubles)
        return n.isEmpty ? [[0, 0], [1, 1]] : n
    }
    /// The editor's points of `ch`; from `curves` read in `body`, so a change to them redraws.
    private func points(_ ch: Int, _ curves: JSON) -> [[Double]] {
        let p = curves[ch].array.map(\.doubles)
        return p.isEmpty ? neutral(ch) : p
    }
    private func colour(_ ch: Int) -> Color { ch < 4 ? Self.rgb[ch] : Self.rgb[0] }
    private var onNeutral: Bool {
        guard let p = dragged.flatMap({ pts?[safe: $0] }), let a = neutral(ch).first, let b = neutral(ch).last else { return false }
        return abs(p[1] - (a[1] + (b[1] - a[1]) * p[0])) < 0.008
    }
    private func send(_ p: [[Double]]) { engine.cmd("curve", ["ch": ch, "points": p]) }

    var body: some View {
        VStack(alignment: .trailing, spacing: 8) {
            Segments(names: names, index: ch - first) { active = first + $0 }
            GeometryReader { g in
                let (iw, ih) = (g.size.width - 2 * pad, g.size.height - 2 * pad)
                let sx = { (x: Double) -> CGFloat in pad + x * iw }
                let sy = { (y: Double) -> CGFloat in pad + (1 - y) * ih }
                // Read here, not in the Canvas closure, where observation does not see them.
                let (curves, samples, strip) = (engine.s["curves"], engine.s["samples"], engine.hueStrip)
                Canvas { ctx, _ in draw(ctx, curves, samples, strip, sx: sx, sy: sy, iw: iw, ih: ih) }
                    // Only the curve and its points take a touch: elsewhere a finger scrolls the panel.
                    .contentShape(reach(curves, samples, sx: sx, sy: sy))
                    .gesture(
                        DragGesture(minimumDistance: 0)
                            .updating($held) { _, held, _ in held = true }
                            .onChanged { v in drag(v, curves, sx: sx, sy: sy, iw: iw, ih: ih) }
                            .onEnded { v in
                                dragged = nil
                                pts = nil
                                if tap.ended(v) { remove(at: v.location, curves, sx: sx, sy: sy) }
                            }
                    )
                    .accessibilityLabel(tr("Curve editor"))
                    #if os(macOS)
                    .overlay { RightClick { remove(at: $0, curves, sx: sx, sy: sy) } }
                    #endif
            }
            // Felt where the dragged point meets the line of no change.
            .sensoryFeedback(.alignment, trigger: onNeutral) { _, on in on }
            // A drag the system cancels does not end.
            .onChange(of: held) { if !held { (pts, dragged) = (nil, nil) } }
            .frame(height: 240)
            .background(Color.black.opacity(0.3), in: .rect(cornerRadius: 12))
            Button(tr("Reset curve")) { send(neutral(ch)) }.buttonStyle(.borderless).font(.callout)
            if !hint.isEmpty { Caption(hint).frame(maxWidth: .infinity, alignment: .leading) }
        }
    }

    private func draw(_ ctx: GraphicsContext, _ curves: JSON, _ samples: JSON, _ strip: [Color], sx: (Double) -> CGFloat, sy: (Double) -> CGFloat, iw: CGFloat, ih: CGFloat) {
        if ch >= 4 {
            for i in 0..<72 {
                let colour = ch == 6 ? Color(white: (Double(i) + 0.5) / 72) : strip[safe: i] ?? .gray
                ctx.fill(Path(CGRect(x: sx(Double(i) / 72), y: pad + ih - 10, width: iw / 72 + 0.5, height: 10)), with: .color(colour))
            }
        }
        var grid = Path()
        for k in 1..<4 {
            let t = Double(k) / 4
            grid.move(to: CGPoint(x: sx(t), y: pad)); grid.addLine(to: CGPoint(x: sx(t), y: pad + ih))
            grid.move(to: CGPoint(x: pad, y: sy(t))); grid.addLine(to: CGPoint(x: pad + iw, y: sy(t)))
        }
        let n = neutral(ch)
        grid.move(to: CGPoint(x: sx(0), y: sy(n[0][1]))); grid.addLine(to: CGPoint(x: sx(1), y: sy(n.last?[1] ?? 1)))
        ctx.stroke(grid, with: .color(.white.opacity(0.1)), lineWidth: 1)
        // Inactive channels faintly behind, the active one on top: as the core samples them, or its points while dragged.
        for c in (first...last).filter({ $0 != ch }) + [ch] {
            let on = c == ch
            if !on && (c >= 4 || points(c, curves) == neutral(c)) { continue }
            ctx.stroke(line(c, samples, sx: sx, sy: sy), with: .color(colour(c).opacity(on ? 1 : 0.35)), lineWidth: on ? 2 : 1.25)
            if on {
                for p in pts ?? points(c, curves) {
                    let r = CGRect(x: sx(p[0]) - 6, y: sy(p[1]) - 6, width: 12, height: 12)
                    ctx.fill(Path(ellipseIn: r), with: .color(colour(c)))
                    ctx.stroke(Path(ellipseIn: r), with: .color(.black.opacity(0.6)), lineWidth: 1.5)
                }
            }
        }
    }

    /// Channel `c` as the core samples it, or the points while one is dragged.
    private func line(_ c: Int, _ samples: JSON, sx: (Double) -> CGFloat, sy: (Double) -> CGFloat) -> Path {
        var line = Path()
        if c == ch, let pts {
            line.addLines(pts.map { CGPoint(x: sx($0[0]), y: sy($0[1])) })
        } else {
            let smp = samples[c].doubles
            line.addLines(smp.enumerated().map { CGPoint(x: sx(Double($0.offset) / Double(max(1, smp.count - 1))), y: sy($0.element)) })
        }
        return line
    }

    /// Where a touch grabs the active curve: a finger's width around its line and points.
    private func reach(_ curves: JSON, _ samples: JSON, sx: (Double) -> CGFloat, sy: (Double) -> CGFloat) -> Path {
        var dots = Path()
        for q in pts ?? points(ch, curves) { dots.addEllipse(in: CGRect(x: sx(q[0]) - 22, y: sy(q[1]) - 22, width: 44, height: 44)) }
        // A union: merely added, a point's circle winds against the stroke and leaves a hole where the point is.
        return line(ch, samples, sx: sx, sy: sy).strokedPath(StrokeStyle(lineWidth: 32, lineCap: .round, lineJoin: .round)).union(dots)
    }

    /// The point near `p` among `from..<to`: a finger's reach.
    private func hit(_ pts: [[Double]], _ p: CGPoint, _ range: Range<Int>, sx: (Double) -> CGFloat, sy: (Double) -> CGFloat) -> Int? {
        func d(_ i: Int) -> CGFloat { hypot(sx(pts[i][0]) - p.x, sy(pts[i][1]) - p.y) }
        return range.filter { d($0) < 22 }.min { d($0) < d($1) }
    }

    private func drag(_ v: DragGesture.Value, _ curves: JSON, sx: (Double) -> CGFloat, sy: (Double) -> CGFloat, iw: CGFloat, ih: CGFloat) {
        var p = pts ?? points(ch, curves)
        if dragged == nil {
            if let i = hit(p, v.startLocation, 0..<p.count, sx: sx, sy: sy) {
                dragged = i
            } else {
                // The new point sits on the curve where it was grabbed, so the line does not jump to the finger.
                let smp = engine.s["samples"][ch].doubles
                let cx = min(1, max(0, (v.startLocation.x - pad) / iw))
                let cy = smp.isEmpty ? min(1, max(0, 1 - (v.startLocation.y - pad) / ih)) : smp[Int((cx * Double(smp.count - 1)).rounded())]
                let i = max(1, p.firstIndex { $0[0] > cx } ?? p.count - 1)
                // A minimum gap, so neighbours never collapse onto one x.
                guard cx - p[i - 1][0] >= 0.01, p[i][0] - cx >= 0.01 else { return }
                p.insert([cx, cy], at: i)
                dragged = i
            }
            origin = CGPoint(x: p[dragged!][0], y: p[dragged!][1])
        }
        guard let i = dragged else { return }
        let lastI = p.count - 1
        var x = p[i][0]
        if i != 0 && i != lastI {
            let lo = p[i - 1][0] + 0.01, hi = p[i + 1][0] - 0.01
            x = lo < hi ? min(hi, max(lo, origin.x + v.translation.width / iw)) : (lo + hi) / 2
        }
        let y = min(1, max(0, origin.y - v.translation.height / ih))
        p[i] = [x, y]
        if engine.c["curvePeriodic"][ch].bool && (i == 0 || i == lastI) {
            p[0][1] = y
            p[lastI][1] = y
        }
        guard p != pts else { return }
        pts = p
        send(p)
    }

    private func remove(at loc: CGPoint, _ curves: JSON, sx: (Double) -> CGFloat, sy: (Double) -> CGFloat) {
        var p = points(ch, curves)
        guard let i = hit(p, loc, 1..<max(1, p.count - 1), sx: sx, sy: sy) else { return }
        p.remove(at: i)
        send(p)
    }
}

#if os(macOS)
/// Where the right button is pressed; every other event goes to what lies under it.
private struct RightClick: NSViewRepresentable {
    let action: (CGPoint) -> Void

    func makeNSView(context: Context) -> View { View() }
    func updateNSView(_ view: View, context: Context) { view.action = action }

    final class View: NSView {
        var action: (CGPoint) -> Void = { _ in }
        override var isFlipped: Bool { true }
        override func hitTest(_ point: NSPoint) -> NSView? {
            NSApp.currentEvent?.type == .rightMouseDown ? super.hitTest(point) : nil
        }
        override func rightMouseDown(with e: NSEvent) { action(convert(e.locationInWindow, from: nil)) }
    }
}
#endif

/// The red, green and blue a mix reads, dark to full.
private let mixTracks = [["#1b1b1b", "#e5534b"], ["#1b1b1b", "#57c46a"], ["#1b1b1b", "#5b8def"]].map { $0.map(Color.init(hex:)) }

/// Channel mixer (`Mixer.qml`): each output channel a mix of the scene's red, green and blue.
private struct Mixer: View {
    @Environment(Engine.self) private var engine
    let mask: Bool
    @State private var row = 0

    var body: some View {
        let names = [tr("Red"), tr("Green"), tr("Blue")]
        if !mask { PreserveLuminance() }
        Segments(names: names, index: row) { row = $0 }
        ForEach(0..<3, id: \.self) { i in
            // Output rows start at 100% of their own channel.
            let coeff = row * 3 + i
            let base: Double = row == i ? 100 : 0
            ValueSlider(label: names[i], value: base + (engine.s["mixer"][coeff].double ?? 0), range: -200...200, neutral: base,
                        track: mixTracks[i]) { engine.cmd("mixer", ["i": coeff, "v": $0 - base]) }
        }
        Caption(tr("Each output channel is a mix of the scene's red, green and blue; 100% of its own channel is no change."))
    }
}

/// One switch of the engine's, for the colour mix and for black & white.
private struct PreserveLuminance: View {
    @Environment(Engine.self) private var engine
    var body: some View {
        SwitchRow(title: tr("Preserve luminance"), subtitle: tr("The mix changes colour, not brightness"), on: !engine.s["mixerFree"].bool) {
            engine.cmd("mixerFree", ["on": !$0])
        }
    }
}

/// Black & white: how much of the scene's red, green and blue makes the grey, as a colour filter before the film did.
private struct BlackAndWhite: View {
    @Environment(Engine.self) private var engine

    /// The classic filters, as the weights of red, green and blue in percent. Each adds up to 100: none brightens a grey.
    private static let filters: [(name: String, hex: String, weights: [Double])] = [
        (tr("Yellow"), "#f4dc4e", [34, 66, 0]), (tr("Orange"), "#ff9f3b", [50, 50, 0]), (tr("Red"), "#e5534b", [100, 0, 0]),
        (tr("Green"), "#57c46a", [0, 100, 0]), (tr("Blue"), "#5b8def", [0, 0, 100]),
    ]

    var body: some View {
        let s = engine.s
        let on = s["mixerMono"].bool
        SwitchRow(title: tr("Black & white"), on: on) { engine.cmd("mixerMono", ["on": $0]) }
        if on {
            let names = [tr("Red"), tr("Green"), tr("Blue")]
            // The engine keeps the distance from the luminance weights, which are no filter.
            let base = (0..<3).map { ((engine.c["luma"][$0].double ?? 0) * 1000).rounded() / 10 }
            let weights = (0..<3).map { base[$0] + (s["mixer"][9 + $0].double ?? 0) }
            let choices = [(name: tr("No filter"), hex: "#8a8a8a", weights: base)] + Self.filters
            let chosen = choices.firstIndex { zip($0.weights, weights).allSatisfy { abs($0 - $1) < 0.05 } }
            HStack(spacing: 0) {
                ForEach(Array(choices.enumerated()), id: \.offset) { n, f in
                    Swatch(name: f.name, hex: f.hex, on: n == chosen) {
                        for i in f.weights.indices { engine.cmd("mixer", ["i": 9 + i, "v": f.weights[i] - base[i]]) }
                    }
                }
            }
            .sensoryFeedback(.tick, trigger: chosen) { _, now in now != nil }
            ForEach(0..<3, id: \.self) { i in
                ValueSlider(label: names[i], value: weights[i], range: -200...200, neutral: base[i], track: mixTracks[i]) {
                    engine.cmd("mixer", ["i": 9 + i, "v": $0 - base[i]])
                }
            }
            PreserveLuminance()
            Caption(tr("Like a colour filter on black & white film: more red brightens skin and darkens skies."))
            Caption(tr("The tools that only change colours are off. To tone the photo, use the colour wheels or the red, green and blue curves."))
        }
    }
}

/// The LUTs applied after the grade (`Looks.qml`), top to bottom, and how they combine.
struct Looks: View {
    @Environment(Engine.self) private var engine
    /// Under the LUT browser: no way back to it from here.
    var docked = false

    var body: some View {
        let s = engine.s
        let looks = s["looks"].array
        if looks.isEmpty {
            Caption(tr("No LUTs: the grade is exported as is.")).frame(maxWidth: .infinity)
        }
        if looks.count > 1 || s["lookBlend"].string == "Mix" {
            BlendPicker(blend: s["lookBlend"].string ?? "Chain") { engine.cmd("lookBlend", ["blend": $0]) }
        }
        ForEach(Array(looks.enumerated()), id: \.offset) { i, l in
            LayerRow(entry: l, row: i, count: looks.count, which: "look", flash: s["flashLook"].int == i)
        }
        if !docked { addButtons }
    }
}

extension Looks {
    /// Not under the LUT browser: no way back to it from there.
    @ViewBuilder fileprivate var addButtons: some View {
        HStack {
            Button(tr("Browse LUTs"), systemImage: "square.grid.3x3") { engine.cmd("browse", ["on": !engine.s["browsing"].bool]) }
                .buttonStyle(.bordered)
            IconButton(tr("Add a LUT from a file"), systemImage: "doc.badge.plus") { engine.cmd("layerAdd", ["which": "look", "kind": "file"]) }
                .buttonStyle(.bordered)
        }
        .frame(maxWidth: .infinity)
        Caption(tr("Applied after the grade, top to bottom, and included in the exported LUT."))
    }
}

/// Chain or mix, with what it means.
struct BlendPicker: View {
    @Environment(Engine.self) private var engine
    let blend: String
    let picked: (String) -> Void

    var body: some View {
        Segments(names: [tr("Chain"), tr("Mix")], index: blend == "Mix" ? 1 : 0) { picked($0 == 1 ? "Mix" : "Chain") }
        Caption(engine.c["blendHint"][blend == "Mix" ? 1 : 0].string ?? "")
    }
}

/// One entry of a stack (`LayerRow.qml`): on/off, intensity, the signal it expects, its place.
struct LayerRow: View {
    @Environment(Engine.self) private var engine
    let entry: JSON
    let row: Int
    let count: Int
    let which: String
    var flash = false

    private func send(_ name: String, _ args: [String: Any] = [:]) {
        engine.cmd(name, args.merging(["which": which, "i": row]) { a, _ in a })
    }

    var body: some View {
        let kind = entry["kind"].string ?? ""
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Toggle(isOn: Binding(get: { entry["on"].bool }, set: { send("layerOn", ["on": $0]) })) { EmptyView() }
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                Text(entry["badge"].string ?? "")
                    .font(.caption2.bold()).foregroundStyle(.secondary)
                    .padding(.horizontal, 5).padding(.vertical, 2)
                    .background(.fill.tertiary, in: .rect(cornerRadius: 4))
                Text(entry["title"].string ?? "").lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 4)
                Group {
                    IconButton(tr("Move up"), systemImage: "chevron.up") { send("layerMove", ["up": true]) }.disabled(row == 0)
                    IconButton(tr("Move down"), systemImage: "chevron.down") { send("layerMove", ["up": false]) }.disabled(row >= count - 1)
                    IconButton(tr("Remove"), systemImage: "trash", role: .destructive) { send("layerRemove") }
                }
                .buttonStyle(.borderless)
            }
            Group {
                if kind != "convert" {
                    ValueSlider(label: tr("Intensity"), value: entry["intensity"].double ?? 100, range: 0...100, neutral: 100, unit: "%") {
                        send("layerIntensity", ["v": $0])
                    }
                }
                if kind == "grade" {
                    Caption(tr("Input: {}", engine.s["sourceProfileName"].key))
                } else {
                    HStack {
                        Text(kind == "convert" ? tr("Convert the signal to") : tr("This LUT was made for:")).font(.caption).foregroundStyle(.secondary)
                        ChoiceMenu(title: tr("Input profile"), names: engine.c["profileNames"].strings, index: entry["inputIndex"].int ?? 0) {
                            send("layerProfile", ["profile": engine.c["profiles"][$0]["key"].key])
                        }
                    }
                }
            }
            .opacity(entry["on"].bool ? 1 : 0.5)
        }
        .padding(10)
        .background(flash ? AnyShapeStyle(Color.orange.opacity(0.25)) : AnyShapeStyle(.fill.tertiary), in: .rect(cornerRadius: 12))
        .animation(.easeOut(duration: 0.6), value: flash)
    }
}

/// Reference match (`MatchPanel.qml`): tones and colours of a reference onto this photo.
struct MatchPanel: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let s = engine.s
        switch s["matching"].string {
        case "busy":
            ProgressView().frame(maxWidth: .infinity)
        case "set":
            // A preset's match has a name and no picture.
            if engine.frame("match").image != nil, s["matchFile"].bool || !(s["matchName"].string ?? "").isEmpty {
                // Over a sized box: filled, a panorama grew wider than the panel, and a portrait took the clicks above it.
                Color.clear
                    .frame(height: 110)
                    .overlay { FrameImage(frame: engine.frame("match"), contentMode: .fill).allowsHitTesting(false) }
                    .clipShape(.rect(cornerRadius: 10))
                    .accessibilityLabel(tr("Reference photo"))
            }
            Text(s["matchName"].string ?? "").font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
            ValueSlider(label: tr("Strength"), value: s["matchAmount"].double ?? 0, range: 0...100, neutral: 100) { engine.cmd("matchAmount", ["v": $0]) }
            HStack {
                Spacer()
                Button(tr("Change…")) { engine.cmd("matchChoose") }
                Button(tr("Remove"), role: .destructive) { engine.cmd("matchClear") }
            }
            .buttonStyle(.borderless)
        default:
            Caption(tr("Make this photo look like a reference: a film still, a photo you love. Tones and colours are matched; refine the rest with the other tools."))
            HStack {
                Button(tr("Choose Reference…")) { engine.cmd("matchChoose") }.buttonStyle(.bordered)
                if s["raw"].bool {
                    Button(tr("Camera JPEG")) { engine.cmd("matchCamera") }.buttonStyle(.borderless)
                        .help(tr("As in camera: match the JPEG the camera embedded in the RAW"))
                }
            }
            .frame(maxWidth: .infinity)
        }
    }
}
