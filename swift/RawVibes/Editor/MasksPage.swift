import SwiftUI

/// The core's icon names (`masks.rs` `Kind::icon`, `Mode::icon`) as SF Symbols.
func symbol(_ icon: String) -> String {
    switch icon {
    case "rawvibes-linear": "square.bottomhalf.filled"
    case "rawvibes-radial": "smallcircle.filled.circle"
    case "rawvibes-brush": "paintbrush.pointed"
    case "rawvibes-tones": "sun.lefthalf.filled"
    case "rawvibes-color": "eyedropper"
    case "rawvibes-sky": "cloud.sun"
    case "rawvibes-background": "mountain.2"
    case "rawvibes-people": "person.2"
    case "rawvibes-subject": "dot.viewfinder"
    case "rawvibes-ai": "sparkles"
    case "list-add": "plus.circle"
    case "rawvibes-subtract": "minus.circle"
    case "rawvibes-intersect": "square.on.square.intersection.dashed"
    default: "circle.dashed"
    }
}

/// The Masks tab (`MasksPage.qml`): adjustments to a part of the photo. The shapes to draw, the photo's
/// masks, the selected one's shapes and adjustments.
struct MasksPage: View {
    @Environment(Engine.self) private var engine
    /// The mask to rename once it is the selected one.
    @State private var renaming: Int?

    private func edit(_ e: Any) { engine.cmd("mask", ["edit": e]) }
    /// Takes the tool for shape `k`, to make a new mask ("New") or a part of the selected one.
    private func arm(_ k: JSON, _ target: Any) { edit(["Arm": [k["key"].any, target]]) }

    var body: some View {
        let f = engine.s["masks"]
        let kinds = engine.c["maskKinds"].array
        let concepts = engine.c["maskAi"].array
        let main = engine.c["maskAiMain"].int ?? 0
        let has = f["selected"].int != nil
        ToolSection(tr("Masks")) {
            HStack(spacing: 6) { tools(kinds, f: f) }
            // The AI shapes as wide as the others: the same five columns, the last one for the rest.
            HStack(spacing: 6) {
                tools(Array(concepts.prefix(main)), f: f)
                Menu {
                    ForEach(Array(concepts.dropFirst(main)), id: \.self) { k in
                        Button(k["name"].string ?? "", systemImage: symbol(k["icon"].key)) { arm(k, "New") }
                    }
                } label: {
                    MaskToolLabel(name: tr("More"), icon: "sparkles", ai: false, held: false)
                }
                .menuStyle(.button)
                .menuIndicator(.hidden)
                .buttonStyle(.plain)
                .frame(maxWidth: .infinity)
            }
            if !f["ai"].isNull { AiStatus(ai: f["ai"], command: "maskModel") }
            if let hint = hint(f) { Caption(hint) }
            VStack(spacing: 2) {
                ForEach(Array(f["list"].array.enumerated()), id: \.offset) { i, e in
                    let off = e["on"] == .bool(false)
                    MaskRow(icon: e["icon"].key, name: e["name"].string ?? "", ai: e["ai"].bool, current: f["selected"].int == i, dim: off) {
                        edit(["Select": i])
                    } trailing: {
                        IconButton(off ? tr("Switch on") : tr("Switch off"), systemImage: off ? "eye.slash" : "eye") { edit(["On": [i, off]]) }
                    }
                    .contextMenu {
                        Button(tr("Rename"), systemImage: "pencil") {
                            if f["selected"].int == i { return engine.renameMask += 1 }
                            renaming = i
                            edit(["Select": i])
                        }
                        Button(tr("Duplicate"), systemImage: "plus.square.on.square") { edit(["Duplicate": i]) }
                        Button(tr("Delete (Del)"), systemImage: "trash", role: .destructive) { edit(["Delete": i]) }
                    }
                    .onHover { edit(["Peek": $0 ? i as Any : NSNull()]) }
                }
            }
            HStack(spacing: 6) {
                Text(tr("Overlay on the photo")).foregroundStyle(.secondary).lineLimit(1)
                Spacer()
                let tips = [tr("Red overlay"), tr("Green overlay"), tr("Blue overlay"), tr("White overlay")]
                ForEach(Array(engine.c["maskTints"].strings.enumerated()), id: \.offset) { i, hex in
                    Button { edit(["Tint": i]) } label: {
                        Circle().fill(Color(hex: hex)).frame(width: 14, height: 14)
                            .padding(6)
                            .background(f["tint"].int == i ? AnyShapeStyle(.fill.secondary) : AnyShapeStyle(.clear), in: .circle)
                    }
                    .buttonStyle(.plain)
                    .help(tips[safe: i] ?? "")
                    .accessibilityLabel(tips[safe: i] ?? "")
                    .accessibilityAddTraits(f["tint"].int == i ? .isSelected : [])
                }
                let hidden = f["show"] == .bool(false)
                IconButton(tr("Show the overlay (O)"), systemImage: hidden ? "eye.slash" : "eye") { edit(["Show": hidden]) }
                    .buttonStyle(.borderless)
            }
        }
        // Each mask has a name field of its own: the keyboard goes to the new one, now there.
        .onChange(of: f["selected"].int) { _, i in
            if i != nil, i == renaming { engine.renameMask += 1 }
            renaming = nil
        }
        if has {
            HStack {
                CommitField(title: tr("Mask name"), value: f["name"].string ?? "", focusOn: engine.renameMask) { edit(["Rename": $0.trimmingCharacters(in: .whitespaces)]) }
                    // A field per mask: text typed for one never lands on the next one selected.
                    .id(f["selected"].int)
                    .font(.headline)
                IconButton(tr("Reset the adjustments"), systemImage: "arrow.uturn.backward") { edit("ResetAdjust") }
                    .buttonStyle(.borderless)
            }
            .padding(.horizontal, 6)
            ValueSlider(label: tr("Amount"), value: f["amount"].double ?? 100, range: 0...100, neutral: 100) { edit(["Amount": $0]) }
                .padding(.horizontal, 6)
            MaskShapes(f: f, kinds: kinds + concepts, edit: edit, arm: arm)
            GradeTools(mask: true)
            if engine.s["raw"].bool {
                PhaseLabel(text: tr("Detail"))
                ToolSection(tr("Deblur")) {
                    ForEach([("deblur_motion", "DeblurMotion", tr("Motion blur")), ("deblur_focus", "DeblurFocus", tr("Out of focus"))], id: \.0) { key, field, label in
                        ValueSlider(label: label, value: f["detail"][key].double ?? 0, range: 0...100) { edit(["Detail": [field, $0]]) }
                    }
                    let deblur = engine.s["develop"]["deblur"]
                    if !deblur.isNull { AiStatus(ai: deblur, command: "deblurModel") }
                } header: { AiBadge() }
                ToolSection(tr("Presence and noise")) {
                    ForEach([("clarity", "Clarity", tr("Clarity"), -100.0), ("sharpness", "Sharpness", tr("Sharpness"), -100), ("dehaze", "Dehaze", tr("Dehaze"), -100),
                             ("noise", "Noise", tr("Luminance noise"), 0), ("color_noise", "ColorNoise", tr("Colour noise"), 0), ("defringe", "Defringe", tr("Defringe"), 0)], id: \.0) { key, field, label, from in
                        ValueSlider(label: label, value: f["detail"][key].double ?? 0, range: from...100) { edit(["Detail": [field, $0]]) }
                    }
                }
            }
            PhaseLabel(text: tr("Effects"))
            ToolSection(tr("Film grain")) {
                ValueSlider(label: tr("Grain"), value: f["grain"].double ?? 0) { edit(["Grain": $0]) }
            }
        }
    }

    private func tools(_ kinds: [JSON], f: JSON) -> some View {
        ForEach(kinds, id: \.self) { k in
            Button { arm(k, "New") } label: {
                MaskToolLabel(name: k["name"].string ?? "", icon: symbol(k["icon"].key), ai: k["ai"].bool,
                              held: f["armedNew"].bool && f["armed"] == k["key"])
            }
            .buttonStyle(.plain)
            .frame(maxWidth: .infinity)
            .help(k["tip"].string ?? "")
        }
    }

    private func hint(_ f: JSON) -> String? {
        #if os(iOS)
        return switch f["armed"].string {
        case "Linear": tr("Drag on the photo from where the mask acts to where it fades out.")
        case "Radial": tr("Drag on the photo from the centre out.")
        case "Color": tr("Tap the colour on the photo.")
        case _ where f["list"].array.isEmpty: tr("Edit only a part of the photo: pick a shape and draw it on the photo.")
        case _ where f["painting"].bool: tr("Paint on the photo with one finger; two move and zoom it.")
        default: nil
        }
        #else
        return switch f["armed"].string {
        case "Linear": tr("Drag on the photo from where the mask acts to where it fades out. Shift keeps it straight.")
        case "Radial": tr("Drag on the photo from the centre out. Shift makes a circle.")
        case "Color": tr("Click the colour on the photo.")
        case _ where f["list"].array.isEmpty: tr("Edit only a part of the photo: pick a shape and draw it on the photo.")
        case _ where f["painting"].bool && f["brush"]["follow"].bool:
            tr("Keep the centre of the brush on what to paint: it stops where the colour changes. Alt erases.")
        case _ where f["painting"].bool: tr("Paint on the photo. Alt erases, [ and ] change the size, Ctrl+wheel too.")
        default: nil
        }
        #endif
    }
}

/// A shape to draw: its icon over its name; held while armed.
private struct MaskToolLabel: View {
    let name: String
    let icon: String
    let ai: Bool
    let held: Bool

    var body: some View {
        VStack(spacing: 4) {
            Image(systemName: icon)
                .font(.system(size: 18))
                .symbolVariant(held ? .fill : .none)
                .overlay(alignment: .topTrailing) {
                    if ai { Image(systemName: "sparkle").font(.system(size: 8, weight: .bold)).foregroundStyle(.purple).offset(x: 6, y: -4) }
                }
            Text(name).font(.caption2).lineLimit(1).minimumScaleFactor(0.8)
        }
        .frame(maxWidth: .infinity, minHeight: 52)
        .foregroundStyle(held ? Color.accentColor : .primary)
        .background(held ? AnyShapeStyle(Color.accentColor.opacity(0.18)) : AnyShapeStyle(.fill.tertiary), in: .rect(cornerRadius: 10))
        .contentShape(.rect)
        .animation(.snappy, value: held)
    }
}

/// Marks what AI does.
struct AiBadge: View {
    var body: some View {
        Image(systemName: "sparkle").font(.caption.weight(.bold)).foregroundStyle(.purple).accessibilityLabel(tr("AI"))
    }
}

/// What AI is up to (`view.rs` `status`): a network to download, the download, the work on the photo.
struct AiStatus: View {
    @Environment(Engine.self) private var engine
    let ai: JSON
    /// What starts and stops its download.
    let command: String

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(markup(ai["text"].string ?? "")).font(.caption)
            if let fraction = ai["fraction"].double {
                ProgressView(value: fraction).accessibilityLabel(tr("Progress"))
            }
            if ai["downloading"].bool {
                Button(tr("Cancel")) { engine.cmd(command, ["get": false]) }.frame(maxWidth: .infinity)
            }
            if ai["missing"].bool {
                Button(tr("Download")) { engine.cmd(command, ["get": true]) }
                    .buttonStyle(.borderedProminent)
                    .frame(maxWidth: .infinity)
            }
        }
        .padding(10)
        .background(.fill.tertiary, in: .rect(cornerRadius: 12))
    }
}

/// A row of the masks or shapes list: picked by tapping.
private struct MaskRow<Trailing: View>: View {
    let icon: String
    let name: String
    let ai: Bool
    let current: Bool
    var dim = false
    let pick: () -> Void
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol(icon)).frame(width: 22).accessibilityHidden(true)
            Text(name).lineLimit(1)
                .accessibilityAddTraits(current ? [.isButton, .isSelected] : .isButton)
                .accessibilityAction(.default, pick)
            if ai { Image(systemName: "sparkle").font(.caption2).foregroundStyle(.purple) }
            Spacer()
            trailing.buttonStyle(.borderless)
        }
        .padding(.horizontal, 10)
        .frame(minHeight: 40)
        .background(current ? AnyShapeStyle(Color.accentColor.opacity(0.2)) : AnyShapeStyle(.clear), in: .rect(cornerRadius: 10))
        .opacity(dim ? 0.5 : 1)
        .contentShape(.rect)
        .onTapGesture(perform: pick)
        .animation(.snappy, value: current)
    }
}

/// The selected mask's shapes, how they combine, and the selected shape's controls (`MaskShapes.qml`).
private struct MaskShapes: View {
    @Environment(Engine.self) private var engine
    let f: JSON
    let kinds: [JSON]
    let edit: (Any) -> Void
    let arm: (JSON, Any) -> Void

    var body: some View {
        let parts = f["parts"].array
        let brush = f["brush"]
        ToolSection(tr("Shapes")) {
            VStack(spacing: 2) {
                ForEach(Array(parts.enumerated()), id: \.offset) { i, e in
                    MaskRow(icon: e["icon"].key, name: e["name"].string ?? "", ai: e["ai"].bool, current: f["part"].int == i) {
                        edit(["Part": i])
                    } trailing: {
                        // The first shape starts the mask; each after it says how it combines, and can go.
                        if i > 0 {
                            IconButton(tr("{}: click to change", e["modeName"].key), systemImage: symbol(e["modeIcon"].key)) {
                                edit(["PartMode": [i, e["modeNext"].any]])
                            }
                        }
                        IconButton(tr("Invert"), systemImage: e["invert"].bool ? "circle.righthalf.filled" : "circle.lefthalf.filled") { edit(["PartInvert": [i, !e["invert"].bool]]) }
                        if parts.count > 1 {
                            IconButton(tr("Remove from the mask"), systemImage: "trash", role: .destructive) { edit(["PartRemove": i]) }
                        }
                    }
                }
            }
            HStack(spacing: 6) {
                let tips = [tr("Add a shape to the mask"), tr("Take a shape out of the mask"), tr("Keep only the mask inside a shape")]
                ForEach(Array(engine.c["maskModes"].array.enumerated()), id: \.offset) { i, mode in
                    Menu {
                        ForEach(kinds, id: \.self) { k in
                            Button(k["name"].string ?? "", systemImage: symbol(k["icon"].key)) { arm(k, ["Part": mode["key"].any]) }
                        }
                    } label: {
                        Label(mode["name"].string ?? "", systemImage: symbol(mode["icon"].key)).font(.caption)
                    }
                    .help(tips[safe: i] ?? "")
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity)
                }
            }
            if f["kind"].string == "Color" {
                Button(tr("Pick another colour"), systemImage: "eyedropper") { edit(["Arm": ["Color", "Replace"]]) }
                    .buttonStyle(f["armedPick"].bool ? AnyButtonStyle(.borderedProminent) : AnyButtonStyle(.bordered))
                    .frame(maxWidth: .infinity)
            }
            if f["kind"].string == "Brush" {
                Segments(names: [tr("Paint"), tr("Erase")], index: brush["erase"].bool ? 1 : 0) { edit(["Erase": $0 == 1]) }
                ValueSlider(label: tr("Size"), value: brush["size"].double ?? 5, range: 5...100, neutral: engine.c["brushSize"].double) { edit(["Brush": ["Size", $0]]) }
                ValueSlider(label: tr("Feather"), value: brush["feather"].double ?? 0, range: 0...100, neutral: 60) { edit(["Brush": ["Feather", $0]]) }
                ValueSlider(label: tr("Flow"), value: brush["flow"].double ?? 1, range: 1...100, neutral: 100) { edit(["Brush": ["Flow", $0]]) }
                SwitchRow(title: tr("Follow edges"), subtitle: tr("Paint only what is like the colour under the centre of the brush (A)"), on: brush["follow"].bool) { edit(["Follow": $0]) }
                if brush["follow"].bool {
                    ValueSlider(label: tr("Edge sensitivity"), value: brush["edges"].double ?? 50, range: 1...100, neutral: 50) { edit(["Brush": ["Edges", $0]]) }
                }
                Button(tr("Clear strokes")) { edit("ClearBrush") }.buttonStyle(.borderless).frame(maxWidth: .infinity)
            }
            ForEach([("grow", tr("Expand or contract"), 0.0, -100.0), ("soft", tr("Feather"), 0, 0), ("low", tr("Darkest tone"), 60, 0),
                     ("high", tr("Brightest tone"), 100, 0), ("range", tr("Range"), 25, 0), ("feather", tr("Feather"), 50, 0),
                     ("opacity", tr("Opacity"), 100, 0)], id: \.0) { key, label, neutral, from in
                if let v = f[key].double {
                    ValueSlider(label: label, value: v, range: from...100, neutral: neutral) { edit(["Field": [key.capitalized, $0]]) }
                }
            }
        }
    }
}
