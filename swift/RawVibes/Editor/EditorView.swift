import SwiftUI

/// The editor (`Main.qml`): the photo (or the grid of all, or the LUT Lab's), the filmstrip under it,
/// the tools in the inspector, the commands in the toolbar.
struct EditorView: View {
    @Environment(Engine.self) private var engine
    @State private var inspector = true
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.colorScheme) private var scheme
    @AppStorage("showStrip") private var showStrip = true
    @FocusState private var canvasFocus: Bool

    private var s: Doc { engine.s }
    /// The floating tools' width, and their distance from the window's edges.
    private static let panel: CGFloat = 380, gap: CGFloat = 10, corner: CGFloat = 22

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ZStack {
                    if s["tab"].string == "lab" {
                        LabCanvas()
                    } else if s["grid"].bool {
                        RollGrid().transition(.opacity)
                    } else {
                        PhotoCanvas()
                    }
                }
                .animation(.smooth(duration: 0.3), value: s["grid"].bool)
                if s["hasPhoto"].bool && s["tab"].string != "lab" && !s["grid"].bool {
                    StatusBar(showStrip: $showStrip)
                }
                if showStrip && !engine.roll.isEmpty {
                    Filmstrip().transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(.snappy, value: showStrip)
            .modifier(OnPreview())
            // The floating tools sit over the photo's background; what is under them moves aside.
            .environment(\.trailingInset, inspector ? Self.panel + 2 * Self.gap : 0)
            .overlay(alignment: .trailing) {
                if inspector {
                    Inspector()
                        .frame(width: Self.panel)
                        .frame(maxHeight: .infinity)
                        // A material, not glass: glass mirrored the photo into the panel even where none lay under it, and
                        // turned the text by what lay behind.
                        .background(.regularMaterial)
                        // Over a preview background of the other scheme the material turned a grey nothing read on: its own
                        // colour goes under it.
                        .background { if scheme != .preview(s["prefs"]["background"].string) { Color.preview(scheme == .dark ? nil : "white") } }
                        .clipShape(.rect(cornerRadius: Self.corner))
                        // All of it takes the pointer: the photo's gestures lie under it.
                        .contentShape(.rect(cornerRadius: Self.corner))
                        .overlay { RoundedRectangle(cornerRadius: Self.corner).strokeBorder(.white.opacity(0.08)) }
                        .shadow(color: .black.opacity(0.25), radius: 18, y: 6)
                        .padding(Self.gap)
                        .transition(still ? .identity : .move(edge: .trailing))
                }
            }
            .animation(.smooth(duration: 0.3), value: inspector)
            .ignoresSafeArea(.container, edges: .bottom)
            .navigationTitle(s["hasPhoto"].bool ? s["title"].string ?? "RawVibes" : "RawVibes")
            .navigationSubtitle(s["photoInfo"].string ?? "")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            // The title and the glass lie on the preview's background, whatever the app's appearance.
            .toolbarColorScheme(.preview(s["prefs"]["background"].string), for: .navigationBar)
            #endif
            .toolbar { toolbar }
            .focusable()
            .focused($canvasFocus)
            .focusEffectDisabled()
            .onKeyPress(phases: .down) { key in keys(key) }
            .onAppear { canvasFocus = true }
            // The LUT browser and the tabs' fields take the keyboard, and leave it to nothing when they go.
            .onChange(of: s["browsing"].bool) { _, browsing in if !browsing { canvasFocus = true } }
            .onChange(of: s["tab"].string) { canvasFocus = true }
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            IconButton(tr("Back to the photos"), systemImage: "chevron.backward") { engine.cmd("libraryShow") }
            IconButton(tr("Open Photo"), systemImage: "photo.badge.plus") { engine.cmd("open") }
        }
        ToolbarItemGroup(placement: .primaryAction) {
            IconButton(tr("Undo"), systemImage: "arrow.uturn.backward") { engine.cmd("undo") }
                .disabled(!s["undo"].bool)
            IconButton(tr("Redo"), systemImage: "arrow.uturn.forward") { engine.cmd("redo") }
                .disabled(!s["redo"].bool)
        }
        ToolbarSpacer(.fixed, placement: .primaryAction)
        ToolbarItemGroup(placement: .primaryAction) {
            toggle(tr("Before / after"), "rectangle.split.2x1", "compare")
            toggle(tr("Show clipping"), "sun.max.trianglebadge.exclamationmark", "overlay")
            toggle(tr("Test chart"), "swatchpalette", "chart")
            IconButton(tr("As in camera: white balance and exposure as shot"), systemImage: "camera") { engine.cmd("asInCamera") }
                .disabled(!s["raw"].bool)
        }
        ToolbarSpacer(.fixed, placement: .primaryAction)
        ToolbarItem(placement: .primaryAction) { PresetsMenu() }
        // Apart from the others: grouped with them, iPadOS drops its colour.
        ToolbarSpacer(.fixed, placement: .primaryAction)
        ToolbarItem(placement: .primaryAction) { ExportMenu() }
        ToolbarSpacer(.fixed, placement: .primaryAction)
        ToolbarItemGroup(placement: .primaryAction) {
            moreMenu
            IconButton(inspector ? tr("Hide panel") : tr("Show panel"), systemImage: "sidebar.trailing") { withAnimation { inspector.toggle() } }
                .keyboardShortcut("i", modifiers: [.command, .option])
        }
    }

    private func toggle(_ title: String, _ icon: String, _ key: String) -> some View {
        let on = s[key].bool
        return IconButton(title, systemImage: icon) { engine.cmd(key, ["on": !on]) }
            .symbolVariant(on ? .fill : .none)
            .tint(on ? .accentColor : nil)
            .accessibilityAddTraits(on ? .isSelected : [])
    }

    private var moreMenu: some View {
        Menu {
            Button(tr("Copy Edits"), systemImage: "doc.on.doc") { engine.cmd("copyEdits") }
                .disabled(!s["hasPhoto"].bool)
            Button(tr("Paste Edits"), systemImage: "doc.on.clipboard") { engine.cmd("pasteEdits") }
                .disabled(!s["clipboard"].bool)
            Button(tr("Paste Edits to All Photos"), systemImage: "square.on.square") { engine.cmd("pasteEditsAll") }
                .disabled(!s["clipboard"].bool || engine.roll.count < 2)
            Button(tr("Reset All Edits"), systemImage: "arrow.counterclockwise", role: .destructive) { engine.cmd("resetAll") }
            Divider()
            Button(tr("Merge Brackets to HDR…"), systemImage: "square.3.layers.3d.down.right") { engine.cmd("mergeHdr") }
            Divider()
            BackgroundPicker()
            Toggle(isOn: $showStrip) { Label(tr("Show the filmstrip"), systemImage: "film") }
            #if os(iOS)
            Divider()
            Button(tr("Keyboard Shortcuts"), systemImage: "keyboard") { engine.showShortcuts = true }
            Button(tr("Preferences"), systemImage: "gearshape") { engine.showPrefs = true }
            #endif
        } label: {
            Label(tr("Main Menu"), systemImage: "ellipsis")
        }
    }

    /// The single-key shortcuts of `Main.qml`: stars, labels, the views. Only while no field has the keyboard.
    private func keys(_ key: KeyPress) -> KeyPress.Result {
        // Heard here before the field in the tools that has the keyboard. F2 and ⌦ come with "function" held: only these count.
        if typingField() != nil {
            guard key.key == .escape else { return .ignored }
            // Out of the field; from the LUTs' search, out of the browser too.
            canvasFocus = true
            if s["browsing"].bool { engine.cmd("escape") }
            return .handled
        }
        guard key.modifiers.isDisjoint(with: [.command, .option, .control]) else { return .ignored }
        let c = key.characters.lowercased()
        let masks = s["tab"].string == "masks"
        switch c {
        case "0", "1", "2", "3", "4", "5": engine.cmd("rate", ["n": Int(c)!, "toggle": false])
        case "6", "7", "8", "9": engine.cmd("mark", ["label": ["Red", "Yellow", "Green", "Blue"][Int(c)! - 6]])
        case "\\": engine.cmd("compare", ["on": !s["compare"].bool])
        case "t": engine.cmd("chart", ["on": !s["chart"].bool])
        case "c": engine.cmd("overlay", ["on": !s["overlay"].bool])
        case "k": engine.cmd("skin", ["on": !s["skin"].bool])
        case "g" where engine.roll.count > 1: engine.cmd("grid", ["on": !s["grid"].bool])
        case "r": engine.cmd("cropEdit", ["on": !s["crop"]["editing"].bool])
        case "b": engine.cmd("browse", ["on": !s["browsing"].bool])
        case "o" where masks: engine.cmd("mask", ["edit": ["Show": !s["masks"]["show"].bool]])
        case "a" where masks: engine.cmd("mask", ["edit": ["Follow": !s["masks"]["brush"]["follow"].bool]])
        case "[" where masks, "]" where masks:
            engine.cmd("mask", ["edit": ["Brush": ["Size", (s["masks"]["brush"]["size"].double ?? 0) + (c == "[" ? -4 : 4)]]])
        default:
            switch key.key {
            case .escape: engine.cmd("escape")
            case .return where s["crop"]["editing"].bool: engine.cmd("cropEdit", ["on": false])
            case .delete where masks, KeyEquivalent("\u{7F}") where masks, .deleteForward where masks: engine.cmd("mask", ["edit": "DeleteSelected"])
            case KeyEquivalent("\u{F705}") where masks: engine.renameMask += 1  // F2
            default: return .ignored
            }
        }
        return .handled
    }
}

/// The open photo's stars and colour label.
private struct Marks: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let s = engine.s
        HStack(spacing: 6) {
            Stars(rating: s["rating"].int ?? 0, size: 13, hit: hitSide(20)) { engine.cmd("rate", ["n": $0, "toggle": true]) }
            Divider().frame(height: 16)
            // The colour labels in a row, as Lightroom's: a click gives one, a second takes it off.
            ForEach(engine.c["labels"].array.filter { engine.labelColours[$0["key"].key] != nil }, id: \.self["key"].key) { l in
                let key = l["key"].key
                let on = s["label"].key == key
                Button {
                    engine.cmd("mark", ["label": on ? "None" : key])
                } label: {
                    Circle()
                        .fill(engine.labelColours[key] ?? .clear)
                        .frame(width: on ? 14 : 11, height: on ? 14 : 11)
                        .overlay { Circle().strokeBorder(.white.opacity(on ? 0.9 : 0), lineWidth: 2) }
                        .frame(width: hitSide(20), height: hitSide(24))
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .help(l["name"].string ?? "")
                .accessibilityLabel(l["name"].string ?? "")
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
    }
}

/// Under the photo: its stars and colour label, then the zoom; out of the photo's way.
private struct StatusBar: View {
    @Environment(Engine.self) private var engine
    @Environment(\.trailingInset) private var inset
    @Binding var showStrip: Bool

    var body: some View {
        // Upright, an iPad has no room for the zoom beside the marks: it pushed the whole editor off the screen. A pinch
        // still zooms.
        ViewThatFits(in: .horizontal) {
            row(zoom: true)
            row(zoom: false)
        }
        .frame(height: hitSide(38))
        .overlay(alignment: .top) { Divider() }
    }

    private func row(zoom: Bool) -> some View {
        HStack {
            Marks()
            Spacer()
            if engine.s["hasPhoto"].bool && !engine.s["chart"].bool { HoldOriginal() }
            if zoom && engine.s["canvas"].string == "image" && !engine.s["chart"].bool { ZoomBar() }
            if !engine.roll.isEmpty {
                Divider().frame(height: 16).padding(.horizontal, 4)
                // One chevron, turned: a swapped symbol faded out where the bar had been instead of moving with it.
                Button { showStrip.toggle() } label: {
                    Image(systemName: "chevron.down").rotationEffect(.degrees(showStrip ? 0 : 180))
                }
                    .accessibilityLabel(showStrip ? tr("Hide the filmstrip") : tr("Show the filmstrip"))
                    .buttonStyle(.borderless)
                    .frame(width: hitSide(30), height: hitSide(28))
                    .contentShape(.rect)
                    .keyboardShortcut("f", modifiers: [.command, .option])
            }
        }
        .padding(.leading, 14)
        .padding(.trailing, 14 + inset)
    }
}

/// Held, the photo as it was; let go, as it is now.
private struct HoldOriginal: View {
    @Environment(Engine.self) private var engine
    @GestureState private var held = false
    /// The before/after split as it was, to put back.
    @State private var was: (on: Bool, at: Double)?

    var body: some View {
        Image(systemName: held ? "eye.fill" : "eye")
            .foregroundStyle(held ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .frame(width: hitSide(30), height: hitSide(28))
            .contentShape(.rect)
            .gesture(DragGesture(minimumDistance: 0).updating($held) { _, held, _ in held = true })
            .sensoryFeedback(.tick, trigger: held)
            // Not the gesture's end, which a cancelled one never has.
            .onChange(of: held) { held ? show() : hide() }
            .onDisappear(perform: hide)
            .help(tr("Hold to see the original"))
            .accessibilityLabel(tr("Hold to see the original"))
            .accessibilityAddTraits(.isButton)
            // VoiceOver cannot hold: one activation shows it, the next puts it back.
            .accessibilityAction { was == nil ? show() : hide() }
    }

    private func show() {
        was = (engine.s["compare"].bool, engine.s["split"].double ?? 0.5)
        engine.cmd("compare", ["on": true])
        // The split only moves while comparing; all the way right, the whole photo is the one before.
        engine.cmd("split", ["x": 1])
    }

    private func hide() {
        guard let was else { return }
        engine.cmd("split", ["x": was.at])
        engine.cmd("compare", ["on": was.on])
        self.was = nil
    }
}

extension EnvironmentValues {
    /// How much of the editor's right side the floating tools cover.
    @Entry var trailingInset: CGFloat = 0
}

/// The canvas and the bars under it on the preview's background, in the scheme that reads on it.
private struct OnPreview: ViewModifier {
    @Environment(Engine.self) private var engine

    // Under iPadOS's toolbar too, glass over the content; the Mac's is a band of its own.
    #if os(iOS)
    private static let edges: Edge.Set = .all
    #else
    private static let edges: Edge.Set = [.horizontal, .bottom]
    #endif

    func body(content: Content) -> some View {
        let name = engine.s["prefs"]["background"].string
        content
            .background(Color.preview(name), ignoresSafeAreaEdges: Self.edges)
            .environment(\.colorScheme, .preview(name))
    }
}
