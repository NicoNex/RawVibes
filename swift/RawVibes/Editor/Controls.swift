import SwiftUI

nonisolated extension Color {
    /// "#rrggbb", as the editor sends colours.
    init(hex: String) {
        let v = UInt32(hex.dropFirst(), radix: 16) ?? 0
        self.init(red: Double(v >> 16 & 0xff) / 255, green: Double(v >> 8 & 0xff) / 255, blue: Double(v & 0xff) / 255)
    }

    static let temperatureTrack = ["#4f86e8", "#e8e8e8", "#f2b84b"].map(Color.init(hex:))
    static let tintTrack = ["#4cbf5a", "#e8e8e8", "#d85bd0"].map(Color.init(hex:))
}

/// A labelled slider (`qt/qml/ValueSlider.qml`): its value, a fill from neutral to it (or a colour track),
/// a double tap back to neutral, the value typed in by tapping it. Dragging follows the finger at once;
/// the editor hears every step, and its answer takes over again when the finger lifts.
struct ValueSlider: View {
    #if os(macOS)
    private static let slop: CGFloat = 0
    #else
    /// How far a finger moves before it drags: time to tell a slide from a scroll.
    private static let slop: CGFloat = 8
    #endif
    let label: String
    let value: Double
    var range: ClosedRange<Double> = -100...100
    var neutral: Double?
    var decimals = 0
    var unit = ""
    var track: [Color] = []
    let moved: (Double) -> Void

    @State private var dragging: Double?
    @State private var typing = false
    @State private var typed = ""
    @Environment(\.isEnabled) private var enabled

    private var rest: Double { neutral ?? (range.lowerBound < 0 && range.upperBound > 0 ? 0 : range.lowerBound) }
    private var shown: Double { dragging ?? value }
    private var step: Double { decimals > 0 ? pow(10, -Double(decimals)) : 1 }
    private func text(_ v: Double) -> String { v.formatted(.number.precision(.fractionLength(decimals))) + unit }
    private func fraction(_ v: Double) -> Double { (v - range.lowerBound) / (range.upperBound - range.lowerBound) }

    private func send(_ v: Double) {
        let v = (min(range.upperBound, max(range.lowerBound, v)) / step).rounded() * step
        if v != value { moved(v) }
    }

    var body: some View {
        VStack(spacing: 2) {
            HStack(spacing: 4) {
                Text(label).foregroundStyle(dragging != nil ? .primary : .secondary).lineLimit(1)
                Spacer(minLength: 4)
                Button(tr("Reset"), systemImage: "arrow.uturn.backward") { send(rest) }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.plain)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .opacity(abs(value - rest) > 1e-9 ? 1 : 0)
                    .disabled(abs(value - rest) <= 1e-9)
                Text(text(shown))
                    .monospacedDigit()
                    .foregroundStyle(dragging != nil ? Color.accentColor : .primary)
                    .frame(minWidth: 56, alignment: .trailing)
                    .contentShape(.rect)
                    .onTapGesture {
                        typed = value.formatted(.number.precision(.fractionLength(decimals)).grouping(.never))
                        typing = true
                    }
                    .popover(isPresented: $typing) {
                        TextField(label, text: $typed)
                            .textFieldStyle(.roundedBorder)
                            .frame(width: 140)
                            #if os(iOS)
                            .keyboardType(.numbersAndPunctuation)
                            #endif
                            .onSubmit {
                                if let v = Double(typed.replacingOccurrences(of: ",", with: ".")) { send(v) }
                                typing = false
                            }
                            .padding()
                            .presentationCompactAdaptation(.popover)
                    }
            }
            .font(.callout)
            GeometryReader { g in
                let w = g.size.width
                let x = fraction(shown) * w
                let n = fraction(rest) * w
                ZStack(alignment: .leading) {
                    if track.count > 1 {
                        Capsule().fill(LinearGradient(colors: track, startPoint: .leading, endPoint: .trailing)).frame(height: 5)
                    } else {
                        Capsule().fill(.quaternary).frame(height: 5)
                        Capsule().fill(.tint).frame(width: abs(x - n), height: 5).offset(x: min(x, n))
                    }
                    Circle()
                        .fill(dragging != nil ? Color.accentColor : .white)
                        .shadow(color: .black.opacity(0.3), radius: 2, y: 1)
                        .frame(width: dragging != nil ? 22 : 18, height: dragging != nil ? 22 : 18)
                        .offset(x: x - (dragging != nil ? 11 : 9))
                }
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
                .gesture(
                    DragGesture(minimumDistance: Self.slop)
                        .onChanged { d in
                            // A finger going up or down scrolls the tools, not this value (iPad).
                            if dragging == nil, Self.slop > 0, abs(d.translation.height) > abs(d.translation.width) { return }
                            let v = range.lowerBound + min(1, max(0, d.location.x / w)) * (range.upperBound - range.lowerBound)
                            let snapped = (v / step).rounded() * step
                            // Under a step of movement: nothing new to render.
                            guard snapped != dragging else { return }
                            withAnimation(.interactiveSpring(duration: 0.12)) { dragging = snapped }
                            send(snapped)
                        }
                        .onEnded { _ in withAnimation(.spring(duration: 0.25)) { dragging = nil } }
                )
                .simultaneousGesture(TapGesture(count: 2).onEnded { send(rest) })
            }
            .frame(height: 28)
            .sensoryFeedback(.alignment, trigger: dragging.map { abs($0 - rest) < step / 2 } ?? false) { _, near in near }
        }
        .opacity(enabled ? 1 : 0.4)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(text(value))
        .accessibilityAdjustableAction { dir in
            let by = (range.upperBound - range.lowerBound) / 50
            send(value + (dir == .increment ? by : -by))
        }
    }
}

/// A collapsible group of controls (`qt/qml/Section.qml`). `eye` names the part it switches off
/// (`command.rs` `off_key`): switched off, its controls dim and the photo shows it neutral.
struct ToolSection<Content: View, Header: View>: View {
    let title: String
    var eye = ""
    var available = true
    @ViewBuilder var header: Header
    @ViewBuilder var content: Content
    @State private var open: Bool
    @Environment(Engine.self) private var engine

    init(_ title: String, eye: String = "", open: Bool = true, available: Bool = true,
         @ViewBuilder content: () -> Content, @ViewBuilder header: () -> Header = { EmptyView() }) {
        self.title = title
        self.eye = eye
        self.available = available
        self.header = header()
        self.content = content()
        _open = State(initialValue: open)
    }

    var body: some View {
        let off = !eye.isEmpty && engine.s["off"].strings.contains(eye)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .rotationEffect(.degrees(open ? 90 : 0))
                Text(title).font(.headline).foregroundStyle(off ? .tertiary : .primary)
                Spacer()
                header
                if !eye.isEmpty {
                    Button(off ? tr("Enable section") : tr("Disable section"), systemImage: off ? "eye.slash" : "eye") {
                        engine.cmd("off", ["key": eye, "off": !off])
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .contentTransition(.symbolEffect(.replace))
                    .frame(width: 32, height: 32)
                }
            }
            .frame(minHeight: 40)
            .contentShape(.rect)
            .onTapGesture { withAnimation(.snappy(duration: 0.25)) { open.toggle() } }
            if open {
                VStack(alignment: .leading, spacing: 10) { content }
                    .padding(.bottom, 12)
                    .opacity(off ? 0.45 : 1)
                    .transition(.opacity.combined(with: .move(edge: .top)))
            }
        }
        .disabled(!available)
        .padding(.horizontal, 14)
        .background(.fill.quinary, in: .rect(cornerRadius: 16))
        .clipped()
    }
}

/// A step of the work, over the sections that make it ("Light and colour", "Detail"…).
struct PhaseLabel: View {
    let text: String
    var body: some View {
        Text(text.uppercased())
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .tracking(0.6)
            .padding(.top, 10)
            .padding(.leading, 4)
    }
}

struct Caption: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(text).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }
}

/// A switch with a title and an optional line under it.
struct SwitchRow: View {
    let title: String
    var subtitle = ""
    let on: Bool
    let toggled: (Bool) -> Void

    var body: some View {
        // The switch at the trailing edge, as in Settings, where the Mac's own style puts it beside the text.
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                if !subtitle.isEmpty { Text(subtitle).font(.caption).foregroundStyle(.secondary) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Toggle(title, isOn: Binding(get: { on }, set: { toggled($0) }))
                .labelsHidden()
                .toggleStyle(.switch)
        }
    }
}

/// A choice among names (`Choice.qml`): a menu picker by index.
struct ChoiceMenu: View {
    let title: String
    let names: [String]
    let index: Int
    let picked: (Int) -> Void

    var body: some View {
        Picker(title, selection: Binding(get: { index }, set: { picked($0) })) {
            ForEach(Array(names.enumerated()), id: \.offset) { i, n in Text(n).tag(i) }
        }
        .pickerStyle(.menu)
        .labelsHidden()
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityLabel(title)
    }
}

/// A few choices side by side (`Toggles.qml`).
struct Segments: View {
    let names: [String]
    let index: Int
    let picked: (Int) -> Void

    var body: some View {
        Picker("", selection: Binding(get: { index }, set: { picked($0) })) {
            ForEach(Array(names.enumerated()), id: \.offset) { i, n in Text(n).tag(i) }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
    }
}
