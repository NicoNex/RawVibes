import SwiftUI

/// LUT Lab (`LabPage.qml`): LUTs, the current grade and profile conversions, chained or mixed into one LUT.
struct LabPage: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let s = engine.s
        let layers = s["lab"].array
        let profiles = engine.c["profiles"].array
        Caption(tr("To convert a LUT from one profile to another: 1) add the LUT, 2) check which profile it was made for, 3) choose the signal you will use the result on, 4) export."))
        HStack {
            Text(tr("1 · Layers")).font(.headline)
            Spacer()
            Menu {
                Button(tr("LUT from file…"), systemImage: "doc") { add("file") }
                Button(tr("LUT selected in the browser"), systemImage: "square.grid.3x3") { add("selected") }
                Button(tr("Current grade"), systemImage: "paintpalette") { add("grade") }
                Button(tr("Profile conversion"), systemImage: "arrow.triangle.2.circlepath") { add("convert") }
            } label: {
                Label(tr("Add layer"), systemImage: "plus")
            }
            .buttonStyle(.bordered)
        }
        .padding(.top, 6)
        if layers.isEmpty {
            VStack(spacing: 8) {
                Caption(tr("No layers."))
                Button(tr("Add a LUT…")) { add("file") }.buttonStyle(.borderedProminent)
            }
            .frame(maxWidth: .infinity)
        }
        ForEach(Array(layers.enumerated()), id: \.offset) { i, l in
            LayerRow(entry: l, row: i, count: layers.count, which: "lab")
        }
        Text(tr("2 · I will use the final LUT on")).font(.headline).padding(.top, 10)
        ChoiceMenu(title: tr("Signal the final LUT will be used on"), names: engine.c["profileNames"].strings,
                   index: max(0, profiles.firstIndex { $0["key"] == s["labInput"] } ?? 0)) {
            engine.cmd("labInput", ["profile": profiles[$0]["key"].any])
        }
        Caption(tr("The camera profile (standard or log) you will load the exported LUT on. The signal is converted automatically to each layer's profile."))
        Text(tr("Layer blending")).font(.headline).padding(.top, 10)
        BlendPicker(blend: s["labBlend"].string ?? "Chain") { engine.cmd("labBlend", ["blend": $0]) }
        if let summary = s["labSummary"].string, !summary.isEmpty {
            Text(summary).font(.caption).padding(10).frame(maxWidth: .infinity, alignment: .leading)
                .background(.fill.tertiary, in: .rect(cornerRadius: 10))
        }
        Text(tr("3 · Export")).font(.headline).padding(.top, 10)
        Menu {
            LutFormats(what: "lab")
        } label: {
            Label(tr("Export LUT"), systemImage: "square.and.arrow.up").frame(maxWidth: .infinity)
        }
        .menuStyle(.button)
        .buttonStyle(.borderedProminent)
        .controlSize(.large)
        .disabled(layers.isEmpty)
    }

    private func add(_ kind: String) { engine.cmd("layerAdd", ["which": "lab", "kind": kind]) }
}

/// LUT Lab's canvas (`LabCanvas.qml`): the combined LUT on the photo.
struct LabCanvas: View {
    @Environment(Engine.self) private var engine
    @Environment(\.trailingInset) private var inset

    var body: some View {
        ZStack {
            if !engine.s["lab"].array.isEmpty && engine.s["hasSource"].bool {
                FrameImage(frame: engine.frame("lab"))
                    .padding(24)
                    .accessibilityLabel(tr("Combined LUT preview"))
            } else {
                VStack(spacing: 12) {
                    Image(systemName: "cube.transparent").font(.system(size: 60, weight: .light)).foregroundStyle(.tertiary)
                    Text("LUT Lab").font(.title2.bold())
                    Text(tr("Combine LUTs, grades and profile conversions: chained or mixed, each with its own intensity.\nE.g. a Fujifilm LUT for F-Log becomes a LUT for V-Log or for the Standard profile."))
                        .multilineTextAlignment(.center).foregroundStyle(.secondary).frame(maxWidth: 460)
                }
                .padding(30)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.trailing, inset)
    }
}

@MainActor private var openInLab: String { tr("Open the selected LUT in LUT Lab (to convert or combine it)") }

/// The LUT library on this photo (`LutBrowser.qml`): each card is the photo through the grade, the looks
/// and that LUT. Pointing at a card (or tapping it) previews it; a double tap adds it to the looks.
struct LutBrowser: View {
    @Environment(Engine.self) private var engine
    @State private var search = ""
    private enum Place { case search, grid }
    @FocusState private var focus: Place?
    @State private var columns = 1
    nonisolated private static let card: CGFloat = 112, gap: CGFloat = 8

    /// The arrows select the next card, Return adds the selected one.
    private func key(_ k: KeyEquivalent, _ proxy: ScrollViewProxy) -> KeyPress.Result {
        let cards = engine.galleryShown
        let at = cards.firstIndex { $0.at == engine.s["selected"].int }
        if k == .return {
            guard let at else { return .ignored }
            engine.cmd("commit", ["i": cards[at].at])
            return .handled
        }
        let by = switch k {
        case .leftArrow: -1
        case .rightArrow: 1
        case .upArrow: -columns
        default: columns
        }
        let next = at.map { $0 + by } ?? 0
        guard let card = cards[safe: next] else { return .handled }
        engine.cmd("selectLut", ["i": card.at])
        proxy.scrollTo(card.at)
        return .handled
    }

    var body: some View {
        let s = engine.s
        let cards = engine.galleryShown
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                IconButton(tr("Back to the grade (B)"), systemImage: "chevron.backward") { engine.cmd("browse", ["on": false]) }
                Text(tr("LUTs")).font(.headline)
                Spacer()
                IconButton(tr("Choose LUT folder"), systemImage: "folder") { engine.cmd("chooseFolder") }
                IconButton(tr("Reload LUTs"), systemImage: "arrow.clockwise") { engine.cmd("reload") }
                IconButton(openInLab, systemImage: "flask") { engine.cmd("openInLab") }
                    .disabled(s["selected"].isNull)
            }
            .buttonStyle(.borderless)
            Caption(s["lutFolder"].string.map { URL(filePath: $0).lastPathComponent } ?? tr("No folder")).lineLimit(1)
            TextField(tr("Search LUTs"), text: $search)
                .textFieldStyle(.roundedBorder)
                .onChange(of: search) { engine.cmd("search", ["text": search]) }
                // The field starts empty each time: so does the search.
                .onAppear {
                    engine.cmd("search", ["text": ""])
                    #if os(macOS)
                    // Once the field is in the window. Not on iPad, whose keyboard would cover the LUTs.
                    DispatchQueue.main.async { focus = .search }
                    #endif
                }
                .focused($focus, equals: .search)
                .onKeyPress(.downArrow) {
                    guard let first = cards.first else { return .ignored }
                    if s["selected"].isNull { engine.cmd("selectLut", ["i": first.at]) }
                    focus = .grid
                    return .handled
                }
            if s["groups"].array.count > 2 {
                ChoiceMenu(title: tr("Subfolder"), names: s["groups"].strings, index: s["groupIndex"].int ?? 0) { engine.cmd("group", ["i": $0]) }
            }
            if cards.isEmpty && !search.isEmpty {
                ContentUnavailableView.search(text: search)
            } else if cards.isEmpty {
                ContentUnavailableView {
                    Label(tr("No LUTs"), systemImage: "cube.transparent")
                } description: {
                    Text(tr("Choose a folder with .cube files"))
                } actions: {
                    Button(tr("Choose LUT folder")) { engine.cmd("chooseFolder") }.buttonStyle(.borderedProminent)
                }
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: Self.card), spacing: Self.gap)], spacing: Self.gap) {
                            ForEach(cards, id: \.at) { i, card in
                                LutCard(i: i, card: card, selected: s["selected"].int == i, previewed: s["candidate"].int == i)
                            }
                        }
                        // As many as the adaptive grid fits: Up and Down go by a row.
                        .onGeometryChange(for: Int.self) { adaptiveColumns($0.size.width, minimum: Self.card, gap: Self.gap) } action: { columns = $0 }
                    }
                    .focusable()
                    .focusEffectDisabled()
                    .focused($focus, equals: .grid)
                    .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .return]) { key($0.key, proxy) }
                }
                // A card clicked: the keys go on from it.
                .onChange(of: s["selected"].int) { _, i in if i != nil { focus = .grid } }
                .onHover { if !$0 { engine.cmd("hover") } }
            }
            // The applied looks under the grid, so a LUT added by mistake goes without leaving the browser.
            if !s["looks"].array.isEmpty {
                ScrollView { VStack(alignment: .leading, spacing: 8) { Looks(docked: true) } }
                    .frame(maxHeight: 280)
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
    }
}

private struct LutCard: View {
    @Environment(Engine.self) private var engine
    let i: Int
    let card: JSON
    let selected: Bool
    let previewed: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Color.clear
                .aspectRatio(1.6, contentMode: .fit)
                .overlay { FrameImage(frame: engine.frame("thumb/\(i)"), contentMode: .fill) }
                .background(.fill.quaternary)
                .clipShape(.rect(cornerRadius: 8))
                .overlay(alignment: .topTrailing) {
                    Text(card["badge"].string ?? "").font(.system(size: 9, weight: .bold))
                        .padding(.horizontal, 4).padding(.vertical, 2)
                        .background(.black.opacity(0.7), in: .rect(cornerRadius: 3))
                        .padding(4)
                }
            Text(card["title"].string ?? "").font(.caption).lineLimit(1)
        }
        .padding(4)
        .background(RoundedRectangle(cornerRadius: 10).strokeBorder(selected ? Color.accentColor : previewed ? .secondary : .clear, lineWidth: 2))
        .contentShape(.rect)
        .onTapGesture(count: 2) { engine.cmd("commit", ["i": i]) }
        .onTapGesture { engine.cmd("selectLut", ["i": i]) }
        .onHover { if $0 { engine.cmd("hover", ["i": i]) } }
        .contextMenu {
            Button(tr("Add"), systemImage: "plus") { engine.cmd("commit", ["i": i]) }
            Button(openInLab, systemImage: "flask") {
                engine.cmd("selectLut", ["i": i])
                engine.cmd("openInLab")
            }
        }
        .help(card["tip"].string ?? "")
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { engine.cmd("selectLut", ["i": i]) }
    }
}
