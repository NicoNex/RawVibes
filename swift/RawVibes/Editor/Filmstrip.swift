import SwiftUI

/// The photos being edited together (`Filmstrip.qml`): tap one to edit it; the filter shows only some.
struct Filmstrip: View {
    @Environment(Engine.self) private var engine
    @Environment(\.trailingInset) private var inset

    var body: some View {
        let shown = engine.rollShown
        let active = shown.first { $0.card["active"].bool }?.card["id"].key
        HStack(spacing: 10) {
            // Its three tools in one column, alike: add, all at once, filter.
            VStack(spacing: 4) {
                IconButton(tr("Add photos to grade together"), systemImage: "plus") { engine.cmd("open") }
                IconButton(tr("Grid of all photos"), systemImage: engine.s["grid"].bool ? "square.grid.2x2.fill" : "square.grid.2x2") {
                    engine.cmd("grid", ["on": !engine.s["grid"].bool])
                }
                .disabled(engine.roll.count < 2)
                Menu {
                    Picker(tr("Filter photos"), selection: Binding(get: { engine.s["rollFilter"].int ?? 0 }, set: { engine.cmd("rollFilter", ["f": $0]) })) {
                        ForEach(Array(engine.c["rollFilters"].strings.enumerated()), id: \.offset) { i, f in Text(f).tag(i) }
                    }
                } label: {
                    Label(tr("Filter photos"), systemImage: "line.3.horizontal.decrease")
                        .symbolVariant((engine.s["rollFilter"].int ?? 0) == 0 ? .none : .circle.fill)
                }
                .menuStyle(.button)
                .menuIndicator(.hidden)
                .labelStyle(.iconOnly)
                .help(tr("Show only some photos: by stars or colour label"))
            }
            .buttonStyle(.borderless)
            .imageScale(.large)
            .frame(width: 28, alignment: .leading)
            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: 8) {
                        ForEach(shown, id: \.card["id"].key) { at, card in
                            RollCard(card: card, compact: true)
                                .frame(width: 118, height: 84)
                                .id(card["id"].key)
                                .onTapGesture { engine.cmd("rollSelect", ["i": at]) }
                                .contextMenu {
                                    Button(tr("Remove from the filmstrip"), systemImage: "xmark", role: .destructive) { engine.cmd("rollRemove", ["i": at]) }
                                }
                                .onAppear { engine.rollSeen("strip", card["id"].int ?? 0, true) }
                                .onDisappear { engine.rollSeen("strip", card["id"].int ?? 0, false) }
                        }
                    }
                    .padding(.vertical, 6)
                }
                .scrollIndicators(.hidden)
                .onChange(of: active) { if let active { withAnimation(.smooth) { proxy.scrollTo(active, anchor: .center) } } }
            }
        }
        .padding(.leading, 14)
        .padding(.trailing, 14 + inset)
        .frame(height: 100)
    }
}

/// A filmstrip photo through its own grade: its label, name and stars.
struct RollCard: View {
    let card: JSON
    var compact = false

    var body: some View {
        let active = card["active"].bool
        VStack(spacing: 3) {
            FrameImage(frame: Engine.shared.frame("roll/\(card["id"].key)"))
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                // The stars over the photo's corner: under it they left the name too little room.
                .overlay(alignment: .bottomTrailing) {
                    if let n = card["rating"].int, n > 0 {
                        Text(String(repeating: "★", count: n))
                            .font(.system(size: compact ? 8 : 11))
                            .foregroundStyle(.yellow)
                            .padding(.horizontal, 3).padding(.vertical, 1)
                            .background(.black.opacity(0.55), in: .capsule)
                            .padding(3)
                    }
                }
            HStack(spacing: 4) {
                if let label = Engine.shared.labelColours[card["label"].key] {
                    Circle().fill(label).frame(width: 6, height: 6)
                }
                Text(card["name"].string ?? "").lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 0)
            }
            .font(compact ? .system(size: 9) : .caption)
            .foregroundStyle(active ? .primary : .secondary)
        }
        .padding(4)
        .background(.fill.quinary, in: .rect(cornerRadius: 10))
        .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(active ? Color.accentColor : .clear, lineWidth: 2) }
        .scaleEffect(active ? 1 : 0.97)
        .animation(.spring(duration: 0.3), value: active)
        .contentShape(.rect)
        .help(card["name"].string ?? "")
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(active ? [.isButton, .isSelected] : .isButton)
    }
}

/// Every filmstrip photo at once, each through its own grade (`RollGrid.qml`): pick one to edit it.
struct RollGrid: View {
    @Environment(Engine.self) private var engine
    @Environment(\.trailingInset) private var inset

    var body: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 240), spacing: 12)], spacing: 12) {
                ForEach(engine.rollShown, id: \.card["id"].key) { at, card in
                    RollCard(card: card)
                        .aspectRatio(1.4, contentMode: .fit)
                        .onTapGesture {
                            engine.cmd("rollSelect", ["i": at])
                            engine.cmd("grid", ["on": false])
                        }
                        .onAppear { engine.rollSeen("grid", card["id"].int ?? 0, true) }
                        .onDisappear { engine.rollSeen("grid", card["id"].int ?? 0, false) }
                }
            }
            .padding(16)
            .padding(.trailing, inset)
        }
    }
}
