import SwiftUI

/// The tools beside the photo (`Sidebar.qml`): the tabs, the scopes (pinned on top or scrolling with the tab),
/// the tab's controls. The LUT browser takes the Grade tab's place while open.
struct Inspector: View {
    @Environment(Engine.self) private var engine
    @AppStorage("scopesPinned") private var pinned = true
    @State private var headerHeight: CGFloat = 0

    private static let tabs: [(key: String, name: String, icon: String)] = [
        ("photo", "Photo", "camera.aperture"), ("grade", "Grade", "paintpalette"), ("masks", "Masks", "circle.dashed.rectangle"),
        ("meta", "Metadata", "tag"), ("lab", "LUT Lab", "flask"),
    ]

    var body: some View {
        let tab = engine.s["tab"].string ?? "photo"
        let browsing = engine.s["browsing"].bool && tab == "grade"
        let header = pinned && tab != "lab"
        let bar = TabBar(tabs: Self.tabs, current: tab) { engine.cmd("tab", ["tab": $0]) }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
        VStack(spacing: 0) {
            if browsing {
                bar
                LutBrowser().padding(14)
            } else {
                ZStack(alignment: .top) {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 10) {
                            if !pinned && tab != "lab" { Scopes(pinned: $pinned) }
                            switch tab {
                            case "grade": GradePage()
                            case "masks": MasksPage()
                            case "meta": MetaPage()
                            case "lab": LabPage()
                            default: PhotoPage()
                            }
                            if tab == "photo" || tab == "grade" {
                                Button(tr("Reset all"), role: .destructive) { engine.cmd("resetAll") }
                                    .buttonStyle(.borderless)
                                    .frame(maxWidth: .infinity)
                                    .padding(.vertical, 14)
                            }
                        }
                        .padding(14)
                    }
                    // One scroll per tab, photo and pin: each opens at its top.
                    .id("\(tab)/\(engine.s["title"].string ?? "")/\(pinned)")
                    .scrollDismissesKeyboard(.interactively)
                    // No animation on a tab change: the pages swap at once.
                    .transaction(value: tab) { $0.animation = nil }
                    // The tools start under the tabs (and the pinned scopes), and pass under them.
                    .safeAreaInset(edge: .top, spacing: 0) { Color.clear.frame(height: headerHeight) }
                    // Beside the scroll, not its overlay: an overlay went with the scroll's id, and the tabs, remade on
                    // every change, lost their drop's slide.
                    VStack(spacing: 0) {
                        bar
                        if header { Scopes(pinned: $pinned).padding(.horizontal, 14) }
                    }
                    // Frosted, so the tools under it blur away (the system's edge effect, behind an empty bar, was not
                    // drawn on iPadOS), and fading out past its grip rather than ending in a line.
                    .background {
                        Rectangle().fill(.regularMaterial)
                            .mask {
                                VStack(spacing: 0) {
                                    Color.black
                                    LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: 18)
                                }
                            }
                            .padding(.bottom, -18)
                    }
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { headerHeight = $0 }
                }
            }
        }
    }
}

/// Histogram, waveform or vectorscope of the graded photo (`Scopes.qml`).
struct Scopes: View {
    @Environment(Engine.self) private var engine
    @Binding var pinned: Bool
    @AppStorage("scopesKind") private var kind = 0
    @AppStorage("scopesHeight") private var height = 110.0
    /// The height while the grip is held: saved once, when let go.
    @State private var dragged: Double?
    @GestureState private var held = false

    var body: some View {
        VStack(spacing: 6) {
            HStack {
                Segments(names: [tr("Histogram"), tr("Waveform"), tr("Vectorscope")], index: kind) { kind = $0 }
                IconButton(tr("Keep scopes in view while scrolling"), systemImage: pinned ? "pin.fill" : "pin") { pinned.toggle() }
                    .buttonStyle(.borderless)
                    .frame(width: hitSide(28), height: hitSide(28))
                    .contentShape(.rect)
            }
            ZStack {
                Color(white: 0.09)
                // Stretched, not filled: a tall scope filled grew wider than the panel, and pushed everything in it out.
                FrameImage(frame: engine.frame(["hist", "wave", "vec"][kind]), contentMode: kind == 2 ? .fit : nil)
                if kind == 2 && engine.s["skin"].bool {
                    // The skin tone line: 123° from +Cb, between red and yellow.
                    GeometryReader { g in
                        let r = min(g.size.width, g.size.height) / 2
                        let c = CGPoint(x: g.size.width / 2, y: g.size.height / 2)
                        Path { p in
                            p.move(to: c)
                            p.addLine(to: CGPoint(x: c.x + r * cos(123 * .pi / 180), y: c.y - r * sin(123 * .pi / 180)))
                        }
                        .stroke(Color(red: 1, green: 0.82, blue: 0.62).opacity(0.9), style: StrokeStyle(lineWidth: 1.5, dash: [3, 2]))
                    }
                }
            }
            .frame(height: dragged ?? height)
            .clipShape(.rect(cornerRadius: 12))
            // The vectorscope's skin tone line, in its corner: beside the selector it made the row too wide.
            .overlay(alignment: .topTrailing) {
                if kind == 2 {
                    IconButton(tr("Skin tone line"), systemImage: "person.crop.circle") { engine.cmd("skin", ["on": !engine.s["skin"].bool]) }
                        .symbolVariant(engine.s["skin"].bool ? .fill : .none)
                        .buttonStyle(.borderless)
                        .foregroundStyle(.white.opacity(0.85))
                        .frame(width: hitSide(28), height: hitSide(28))
                        .contentShape(.rect)
                        .padding(2)
                }
            }
            // A grip to set the height.
            Capsule().fill(.tertiary).frame(width: 36, height: 4).frame(maxWidth: .infinity, minHeight: 14)
                .contentShape(.rect)
                // In the window's space: the grip moves with the height, so its own space would shake.
                // Before the scroll's own pan, which took the drag when the scopes scroll with the tab.
                .highPriorityGesture(DragGesture(minimumDistance: 0, coordinateSpace: .global)
                    .updating($held) { _, held, _ in held = true }
                    .onChanged { v in dragged = min(320, max(50, height + v.translation.height)) })
                // Not `onEnded`, which a cancelled drag never calls: unsaved, the height was lost on pinning.
                .onChange(of: held) { if !held { save() } }
                // Nor does the grip let go if a tab or pin change takes it away, still held.
                .onDisappear(perform: save)
                .accessibilityHidden(true)
        }
    }

    private func save() {
        if let dragged { height = dragged }
        dragged = nil
    }
}

/// The inspector's tabs: an icon over its name, the current one lit by a drop of tinted glass that
/// travels to the next.
private struct TabBar: View {
    let tabs: [(key: String, name: String, icon: String)]
    let current: String
    let pick: (String) -> Void
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        HStack(spacing: 2) {
            ForEach(tabs, id: \.key) { t in
                let on = t.key == current
                Button { pick(t.key) } label: {
                    VStack(spacing: 3) {
                        // Outlined even when current: not all of these symbols have a filled form.
                        Image(systemName: t.icon)
                            .font(.system(size: 17, weight: .medium))
                            .frame(height: 22)
                        Text(tr(t.name)).font(.caption2.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.8)
                    }
                    .foregroundStyle(on ? AnyShapeStyle(.white) : AnyShapeStyle(.secondary))
                    .frame(maxWidth: .infinity, minHeight: 48)
                    .contentShape(.capsule)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tr(t.name))
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        // Plain fills, not glass: the bar sits on the panel's glass, and glass cannot sample glass.
        .padding(4)
        .background {
            GeometryReader { g in
                let i = CGFloat(tabs.firstIndex { $0.key == current } ?? 0)
                let w = (g.size.width - 8 - 2 * CGFloat(tabs.count - 1)) / CGFloat(max(1, tabs.count))
                ZStack(alignment: .topLeading) {
                    Capsule().fill(.fill.tertiary)
                    Capsule().fill(.tint)
                        .frame(width: w, height: g.size.height - 8)
                        .offset(x: 4 + i * (w + 2), y: 4)
                }
            }
        }
        .animation(still ? nil : .bouncy(duration: 0.4), value: current)
    }
}

/// The Photo tab (`PhotoPage.qml`): the photo's signal, then its development (RAWs only), in the order
/// it is usually done: light and colour, geometry, detail, then the vignette and the grain.
struct PhotoPage: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let s = engine.s
        let dev = s["develop"]
        let raw = s["raw"].bool
        let ws = dev["asShot"]
        let kelvins = engine.c["kelvinRange"].doubles
        let detail = { (label: String, key: String, from: Double?, to: Double?, decimals: Int) -> ValueSlider in
            ValueSlider(label: label, value: dev["detail"][key].double ?? 0,
                        range: (from ?? -100)...(to ?? 100), neutral: engine.c["detailDefaults"][key].double,
                        decimals: decimals) { engine.cmd("detail", ["key": key, "v": $0]) }
        }
        let d = { (label: String, key: String) in detail(label, key, nil, nil, 0) }
        let d0 = { (label: String, key: String) in detail(label, key, 0, nil, 0) }

        ToolSection(tr("Input profile")) {
            ChoiceMenu(title: tr("Input profile"), names: engine.c["profileNames"].strings, index: s["profileIndex"].int ?? 0) {
                engine.cmd("profile", ["profile": engine.c["profiles"][$0]["key"].key])
            }
            Caption(s["profileHint"].string ?? "")
        }
        ToolSection(tr("HDR")) {
            SwitchRow(title: tr("HDR preview"), subtitle: tr("On an HDR screen, the brighter highlights the HDR exports carry"), on: s["hdrPreview"].bool) {
                engine.cmd("hdrPreview", ["on": $0])
            }
            ValueSlider(label: tr("Headroom"), value: s["headroom"].double ?? 2, range: 1...3, neutral: 2, decimals: 1) { engine.cmd("headroom", ["v": $0]) }
            Caption(tr("Stops above SDR white the highlights of a RAW or log photo reach in the HDR exports (JPEG HDR, JPEG XL, AVIF, PNG HDR). The SDR photo, the grade and the LUT stay as they are."))
        }
        // As the Grade tab's note on top: one heading per step, the LUT note in small print over them.
        Caption(tr("Not in the exported LUT")).padding(.leading, 4).padding(.top, 10)
        // Why the sections under it are dimmed; once loaded, as only then is it known.
        if s["hasPhoto"].bool, !raw, s["canvas"].string == "image" { Caption(tr("RAW development: open a RAW file to use it")).padding(.leading, 4) }
        PhaseLabel(text: tr("Light and colour"))
        ToolSection(tr("White balance"), eye: "d:WhiteBalance", available: raw) {
            HStack {
                ChoiceMenu(title: tr("White balance preset"), names: engine.c["wbPresets"].strings, index: dev["wbRow"].int ?? 0) { engine.cmd("wbPreset", ["i": $0]) }
                IconButton(tr("Pick a neutral grey on the photo (Escape cancels)"), systemImage: "eyedropper") { engine.cmd("pick", ["on": !s["picker"].bool]) }
                    .symbolVariant(s["picker"].bool ? .fill : .none)
                    .buttonStyle(.bordered)
                    .tint(s["picker"].bool ? .accentColor : nil)
            }
            ValueSlider(label: tr("Temperature"), value: dev["kelvin"].double ?? 5500, range: (kelvins.first ?? 2000)...(kelvins.last ?? 12000),
                        neutral: ws[0].double, unit: " K", track: Color.temperatureTrack) { engine.cmd("kelvin", ["v": $0]) }
            ValueSlider(label: tr("Tint"), value: dev["tint"].double ?? 0, neutral: ws[1].double, track: Color.tintTrack) { engine.cmd("tint", ["v": $0]) }
        } header: {
            IconButton(tr("As in camera: white balance as shot"), systemImage: "camera") { engine.cmd("asShot") }
                .buttonStyle(.borderless)
        }
        ToolSection(tr("Exposure"), eye: "d:Exposure", available: raw) {
            ValueSlider(label: tr("Exposure"), value: dev["exposure"].double ?? 0, range: -3...3, decimals: 2, unit: " EV") { engine.cmd("rawExposure", ["v": $0]) }
        } header: {
            IconButton(tr("As in camera: the exposure the camera asks for"), systemImage: "camera") { engine.cmd("cameraExposure") }
                .buttonStyle(.borderless)
        }
        ToolSection(tr("Shadows and highlights"), eye: "d:Tones", available: raw) {
            d(tr("Highlights"), "highlights")
            d(tr("Shadows"), "shadows")
            Caption(tr("Brightens or darkens whole areas and stops at their edges: no halos, detail kept."))
        }
        ToolSection(tr("Presence"), eye: "d:Presence", available: raw) {
            d(tr("Dehaze"), "dehaze")
            d0(tr("Local contrast"), "local_contrast")
        }
        PhaseLabel(text: tr("Geometry"))
        ToolSection(tr("Lens"), eye: "d:Lens", available: raw) {
            LensProfile()
            Group {
                d0(tr("Distortion"), "lens_dist_amount")
                d0(tr("Vignetting"), "lens_vig_amount")
                SwitchRow(title: tr("Chromatic aberration"), subtitle: tr("The profile's lateral CA correction"), on: dev["lensTca"].bool) { engine.cmd("lensTca", ["on": $0]) }
            }
            .disabled(!dev["lensProfile"].bool)
            Text(tr("Manual corrections")).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 6)
            d(tr("Distortion"), "lens_distortion")
            d(tr("Vignetting"), "lens_vignette")
            d(tr("Midpoint"), "lens_vignette_mid")
            d(tr("Red/cyan fringe"), "lens_ca_red")
            d(tr("Blue/yellow fringe"), "lens_ca_blue")
            d0(tr("Purple fringe"), "defringe")
            d0(tr("Green fringe"), "defringe_green")
            SwitchRow(title: tr("Automatic chromatic aberration"), subtitle: tr("Removes red/cyan fringes"), on: dev["caCorrect"].bool) { engine.cmd("caCorrect", ["on": $0]) }
        }
        ToolSection(tr("Crop"), eye: "crop", available: s["hasPhoto"].bool && !s["chart"].bool) {
            HStack {
                ChoiceMenu(title: tr("Aspect ratio"), names: engine.c["ratios"].strings, index: s["crop"]["ratio"].int ?? 0) { engine.cmd("cropRatio", ["i": $0]) }
                IconButton(tr("Swap orientation"), systemImage: "rectangle.portrait.rotate") { engine.cmd("cropSwap") }
                    .buttonStyle(.bordered)
                    .disabled(!s["crop"]["swappable"].bool)
            }
            HStack(alignment: .bottom) {
                ValueSlider(label: tr("Straighten"), value: s["crop"]["angle"].double ?? 0, range: -45...45, decimals: 1, unit: "°") { engine.cmd("cropAngle", ["v": $0]) }
                IconButton(tr("Straighten along a line: drag over a horizon or an edge"), systemImage: "level") { engine.cmd("level", ["on": !s["crop"]["levelling"].bool]) }
                    .buttonStyle(.bordered)
                    .tint(s["crop"]["levelling"].bool ? .accentColor : nil)
            }
            HStack {
                let editing = s["crop"]["editing"].bool
                Button(editing ? tr("Done") : tr("Edit crop"), systemImage: "crop") { engine.cmd("cropEdit", ["on": !editing]) }
                    .buttonStyle(editing ? AnyButtonStyle(.borderedProminent) : AnyButtonStyle(.bordered))
                    .frame(maxWidth: .infinity)
                Button(tr("Reset")) { engine.cmd("cropReset") }.buttonStyle(.borderless)
            }
        }
        PhaseLabel(text: tr("Detail"))
        ToolSection(tr("Noise reduction"), eye: "d:Noise", available: raw) {
            let ai = dev["nrAi"].bool
            Segments(names: [tr("Classic"), tr("AI")], index: ai ? 1 : 0) { engine.cmd("nrAi", ["on": $0 == 1]) }
            if dev["aiBusy"].bool && ai {
                HStack {
                    ProgressView(value: dev["aiFraction"].double ?? 0) { Text(tr("Denoising…")).font(.caption) }
                    IconButton(tr("Stop and use classic noise reduction"), systemImage: "stop.circle") { engine.cmd("nrAi", ["on": false]) }
                        .buttonStyle(.borderless)
                }
            }
            if let msg = dev["aiMsg"].string { Caption(msg).foregroundStyle(.tint) }
            if ai {
                d0(tr("Strength"), "nr_ai_strength")
            } else {
                d0(tr("Luminance"), "nr_luma")
                d0(tr("Detail"), "nr_detail").disabled((dev["detail"]["nr_luma"].double ?? 0) <= 0)
            }
            d0(tr("Chrominance"), "nr_chroma")
        }
        ToolSection(tr("Deblur"), eye: "d:Deblur", available: raw) {
            d0(tr("Motion blur"), "deblur_motion")
            d0(tr("Out of focus"), "deblur_focus")
            if !dev["deblur"].isNull { AiStatus(ai: dev["deblur"], command: "deblurModel") }
            Caption(tr("For photos taken with a shaking camera, subjects that moved or focus that missed. To sharpen only a part, use the same sliders in a mask."))
        } header: { AiBadge() }
        ToolSection(tr("Detail"), eye: "d:Detail", available: raw) {
            d0(tr("Capture sharpening"), "sharpen")
            detail(tr("Capture radius"), "sharpen_radius", 0.5, 2, 1)
            d0(tr("Sharpening"), "usm")
            detail(tr("Sharpening radius"), "usm_radius", 0.5, 3, 1)
            d0(tr("Sharpening threshold"), "usm_threshold")
        }
        PhaseLabel(text: tr("Effects"))
        ToolSection(tr("Vignette"), eye: "g:Vignette", open: false) {
            ParamSlider(tr("Amount"), "vignette")
            ParamSlider(tr("Midpoint"), "vignette_mid")
            ParamSlider(tr("Roundness"), "vignette_round")
            ParamSlider(tr("Feather"), "vignette_feather")
        }
        ToolSection(tr("Film grain"), eye: "g:Grain", open: false) {
            ChoiceMenu(title: tr("Film"), names: engine.c["films"].strings, index: s["film"].int ?? 0) { engine.cmd("film", ["i": $0]) }
            ParamSlider(tr("Amount"), "grain", range: 0...100)
            ParamSlider(tr("Size"), "grain_size")
            ParamSlider(tr("Roughness"), "grain_roughness")
            ParamSlider(tr("Colour"), "grain_color", range: 0...100)
            ParamSlider(tr("In the shadows"), "grain_shadows")
            ParamSlider(tr("In the highlights"), "grain_highlights")
        }
    }
}

/// The lensfun profile of the open RAW (`LensProfile.qml`): found from its EXIF or chosen, with the focal
/// length and aperture to read it at when the photo does not say.
struct LensProfile: View {
    @Environment(Engine.self) private var engine
    @State private var choosing = false
    @State private var search = ""

    var body: some View {
        let dev = engine.s["develop"]
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                VStack(alignment: .leading, spacing: 0) {
                    Text(tr("Profile"))
                    Text(dev["lensStatus"].string ?? "—").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
                Button(tr("Change…")) {
                    choosing = true
                    engine.cmd("lensSearch", ["text": search])
                }
                .buttonStyle(.borderless)
                .popover(isPresented: $choosing) {
                    NavigationStack {
                        List {
                            Button(tr("Automatic (from the photo)")) { engine.cmd("lensPick"); choosing = false }
                            Button(tr("No profile")) { engine.cmd("lensNone"); choosing = false }
                            ForEach(dev["lensResults"].array, id: \.self) { l in
                                Button("\(l["maker"].string ?? "") \(l["model"].string ?? "")") {
                                    engine.cmd("lensPick", ["maker": l["maker"].key, "model": l["model"].key])
                                    choosing = false
                                }
                            }
                        }
                        .searchable(text: $search, prompt: tr("Search lenses"))
                        .onChange(of: search) { engine.cmd("lensSearch", ["text": search]) }
                    }
                    .frame(minWidth: 340, minHeight: 420)
                }
            }
            if dev["lensAsked"].bool {
                let focal = dev["lensFocal"].double ?? 0
                let aperture = dev["lensAperture"].double ?? 0
                Stepper(value: Binding(get: { focal.rounded() }, set: { engine.cmd("lensManual", ["focal": $0, "aperture": aperture]) }), in: 0...2000) {
                    LabeledContent(tr("Focal length (mm)"), value: "\(Int(focal))")
                }
                Stepper(value: Binding(get: { aperture }, set: { engine.cmd("lensManual", ["focal": focal, "aperture": $0]) }), in: 0...64, step: 0.1) {
                    LabeledContent(tr("Aperture (f/)"), value: aperture.formatted(.number.precision(.fractionLength(1))))
                }
            }
        }
    }
}

/// A button style chosen at run time (prominent while a mode is on): `.tint` alone leaves `.bordered` looking the same.
struct AnyButtonStyle: PrimitiveButtonStyle {
    private let make: (Configuration) -> AnyView
    init<S: PrimitiveButtonStyle>(_ style: S) { make = { c in AnyView(Button(role: c.role, action: c.trigger) { c.label }.buttonStyle(style)) } }
    func makeBody(configuration: Configuration) -> some View { make(configuration) }
}
