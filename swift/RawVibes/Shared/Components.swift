import SwiftUI

/// A frame of the editor, as it arrives: nothing until it does, then fades in.
struct FrameImage: View {
    let frame: Frame
    /// `nil` stretches it to its frame.
    var contentMode: ContentMode? = .fit

    var body: some View {
        if let image = frame.image {
            let picture = Image(decorative: image, scale: 1).resizable().interpolation(.high)
            Group {
                if let contentMode { picture.aspectRatio(contentMode: contentMode) } else { picture }
            }
            .transition(.opacity)
        }
    }
}

extension SensoryFeedback {
    /// A choice made or a switch flipped. The Mac's trackpad has no feel for a selection, only for alignments and levels.
    static var tick: SensoryFeedback {
        #if os(macOS)
        .levelChange
        #else
        .selection
        #endif
    }
}

/// A button that shows only its symbol, its name in the tooltip (which a bare icon-only label does not give).
struct IconButton: View {
    let title: String
    let systemImage: String
    var role: ButtonRole?
    let action: () -> Void

    init(_ title: String, systemImage: String, role: ButtonRole? = nil, action: @escaping () -> Void) {
        (self.title, self.systemImage, self.role, self.action) = (title, systemImage, role, action)
    }

    var body: some View {
        Button(title, systemImage: systemImage, role: role, action: action)
            .labelStyle(.iconOnly)
            .help(title)
    }
}

#if os(iOS)
/// What is a window on the Mac, as iPad's sheet: with a title and a button to close it.
struct DoneSheet<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            content
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button(tr("Done")) { dismiss() } } }
        }
    }
}
#endif

/// How many columns `GridItem(.adaptive(minimum:), spacing:)` makes of `width`, for the keys that go by a row.
nonisolated func adaptiveColumns(_ width: CGFloat, minimum: CGFloat, gap: CGFloat) -> Int {
    max(1, Int((width + gap) / (minimum + gap)))
}

/// A control's least side: `pointer` on the Mac, a fingertip (44) on iPad.
func hitSide(_ pointer: CGFloat) -> CGFloat {
    #if os(iOS)
    max(pointer, 44)
    #else
    pointer
    #endif
}

/// Five stars; tapping the lit last one clears them (the editor's `toggle`).
struct Stars: View {
    let rating: Int
    var size: CGFloat = 15
    /// The width each star takes: a finger's on iPad, less under a grid tile on the Mac.
    var hit: CGFloat = 22
    let rate: (Int) -> Void

    var body: some View {
        HStack(spacing: 2) {
            ForEach(1...5, id: \.self) { n in
                Button {
                    rate(n)
                } label: {
                    Image(systemName: n <= rating ? "star.fill" : "star")
                        .font(.system(size: size))
                        .foregroundStyle(n <= rating ? AnyShapeStyle(.yellow) : AnyShapeStyle(.secondary))
                        .contentTransition(.symbolEffect(.replace))
                        .frame(minWidth: hit, minHeight: max(hit, min(hit + 6, 34)))
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("\(tr("Stars")) \(n)")
            }
        }
        // On the group, not a "selected" star: a library tile, which reads as one element, would pass for a picked one.
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(tr("Stars")) \(rating)/5")
        .sensoryFeedback(.tick, trigger: rating)
    }
}

/// The selection tick of a photo: a circle, filled when picked.
struct PickCircle: View {
    let picked: Bool
    let toggle: () -> Void

    var body: some View {
        Button(action: toggle) {
            Image(systemName: picked ? "checkmark.circle.fill" : "circle")
                .font(.system(size: 26, weight: .medium))
                .symbolRenderingMode(.palette)
                .foregroundStyle(picked ? .white : .white.opacity(0.9), picked ? Color.accentColor : .black.opacity(0.25))
                .shadow(color: .black.opacity(0.35), radius: 3, y: 1)
                .contentTransition(.symbolEffect(.replace))
                .frame(width: 44, height: 44)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(picked ? tr("Selected") : tr("Select"))
        .sensoryFeedback(.tick, trigger: picked)
    }
}

/// The editor's messages, at the bottom: glass capsules that go by themselves.
struct ToastStack: View {
    @Environment(Engine.self) private var engine
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        GlassEffectContainer(spacing: 8) {
            VStack(spacing: 8) {
                ForEach(engine.toasts) { t in
                    HStack(spacing: 12) {
                        Text(t.text).font(.callout).lineLimit(3)
                        if !t.action.isEmpty {
                            Button(t.action) { engine.act(on: t) }
                                .buttonStyle(.glassProminent)
                        }
                    }
                    .padding(.horizontal, 18)
                    .padding(.vertical, 10)
                    .glassEffect(.regular, in: .capsule)
                    .onTapGesture { engine.dismiss(t) }
                    // Glass materializes rather than fades.
                    .glassEffectTransition(.materialize)
                    .transition(still ? .identity : .move(edge: .bottom))
                }
            }
        }
        .animation(.spring(duration: 0.35), value: engine.toasts)
        .padding(.bottom, 20)
    }
}

/// The editor's text with its <b> and <a href> markup (`StyledText` in QML), as an attributed string.
func markup(_ html: String) -> AttributedString {
    let md = html.replacing(/<a href="([^"]*)">([^<]*)<\/a>/) { "[\($0.2)](\($0.1))" }
        .replacingOccurrences(of: "<b>", with: "**").replacingOccurrences(of: "</b>", with: "**")
    return (try? AttributedString(markdown: md)) ?? AttributedString(html)
}
