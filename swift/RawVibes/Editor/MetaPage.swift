import SwiftUI

/// The Metadata tab (`MetaPage.qml`): what the camera recorded (read only) and the photo's own title,
/// keywords, rights and location. Each keystroke is sent: switching photo keeps what was typed.
struct MetaPage: View {
    @Environment(Engine.self) private var engine
    @State private var newKeyword = ""
    #if os(macOS)
    @Environment(\.openSettings) private var openSettings
    #endif

    var body: some View {
        let s = engine.s
        let m = s["meta"]
        let cam = s["camera"].strings
        let keywords = m["keywords"].strings
        let field = { (key: String, title: String) in
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(.caption).foregroundStyle(.secondary)
                CommitField(title: title, value: m[key].string ?? "", live: true, prompt: "") { engine.cmd("meta", ["field": key, "text": $0]) }
                    // A field per photo: text typed for one never lands on the next one.
                    .id(engine.s["title"].string)
                    .textFieldStyle(.roundedBorder)
            }
        }
        let withDefault = { (title: String, key: String) in
            guard let d = m[key].string, !d.isEmpty else { return title }
            return tr("{} (empty: {})", title, d)
        }
        VStack(alignment: .leading, spacing: 14) {
            // The shot card.
            Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 10) {
                GridRow { fact(tr("Shot"), cam[safe: 0]).gridCellColumns(2) }
                GridRow { fact(tr("Exposure"), cam[safe: 1]); fact(tr("Focal length"), cam[safe: 2]) }
                GridRow { fact(tr("Taken"), cam[safe: 3]); fact(tr("GPS location"), cam[safe: 4]) }
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(LinearGradient(colors: [Color.orange.opacity(0.16), Color.primary.opacity(0.05)], startPoint: .top, endPoint: .bottom),
                        in: .rect(cornerRadius: 18))
            PhaseLabel(text: tr("Description"))
            field("title", tr("Title"))
            field("caption", tr("Caption"))
            PhaseLabel(text: tr("Keywords"))
            if !keywords.isEmpty {
                FlowLayout(spacing: 6) {
                    ForEach(Array(keywords.enumerated()), id: \.offset) { i, word in
                        Button {
                            var rest = keywords
                            rest.remove(at: i)
                            setKeywords(rest)
                        } label: {
                            Label(word, systemImage: "xmark").labelStyle(TrailingIcon())
                        }
                        .buttonStyle(.bordered)
                        .buttonBorderShape(.capsule)
                        .accessibilityLabel(tr("Remove “{}”", word))
                    }
                }
            }
            TextField(tr("Add keywords…"), text: $newKeyword)
                .textFieldStyle(.roundedBorder)
                .onSubmit {
                    let word = newKeyword.trimmingCharacters(in: .whitespaces)
                    guard !word.isEmpty else { return }
                    setKeywords(keywords + [word])
                    newKeyword = ""
                }
            PhaseLabel(text: tr("Rights"))
            field("creator", withDefault(tr("Creator"), "creatorDefault"))
            field("copyright", withDefault(tr("Copyright"), "copyrightDefault"))
            PhaseLabel(text: tr("Location"))
            field("city", tr("City"))
            field("country", tr("Country"))
            Text(markup(s["policyNote"].string ?? ""))
                .font(.caption)
                .foregroundStyle(.secondary)
                .environment(\.openURL, OpenURLAction { _ in
                    #if os(macOS)
                    openSettings()
                    #else
                    engine.showPrefs = true
                    #endif
                    return .handled
                })
        }
        .disabled(!s["hasPhoto"].bool)
    }

    private func setKeywords(_ words: [String]) {
        engine.cmd("meta", ["field": "keywords", "text": words.joined(separator: ", ")])
    }

    private func fact(_ title: String, _ value: String?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.caption).foregroundStyle(.secondary)
            Text(value ?? "—")
        }
    }
}

private struct TrailingIcon: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 6) {
            configuration.title
            configuration.icon.font(.caption2)
        }
    }
}

/// Lays its children in rows, wrapping where the width ends (keyword chips).
struct FlowLayout: Layout {
    var spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = rows(width: proposal.width ?? .infinity, subviews)
        let width = rows.map { $0.last.map { $0.x + $0.size.width } ?? 0 }.max() ?? 0
        return CGSize(width: width, height: rows.last.flatMap { r in r.map { $0.y + $0.size.height }.max() } ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (i, p) in rows(width: bounds.width, subviews).flatMap({ $0 }).enumerated() {
            subviews[i].place(at: CGPoint(x: bounds.minX + p.x, y: bounds.minY + p.y), proposal: ProposedViewSize(p.size))
        }
    }

    private func rows(width: CGFloat, _ subviews: Subviews) -> [[(x: CGFloat, y: CGFloat, size: CGSize)]] {
        var rows: [[(x: CGFloat, y: CGFloat, size: CGSize)]] = [[]]
        var (x, y, rowHeight) = (CGFloat(0), CGFloat(0), CGFloat(0))
        for v in subviews {
            let size = v.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > width {
                rows.append([])
                (x, y, rowHeight) = (0, y + rowHeight + spacing, 0)
            }
            rows[rows.count - 1].append((x, y, size))
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
        return rows
    }
}
