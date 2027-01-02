import SwiftUI

/// Preferences (`qt/qml/PrefsDialog.qml`): the LUT library, how RAWs preview, what exports carry.
/// The Mac's Settings window; a sheet on iPad.
struct PreferencesView: View {
    @Environment(Engine.self) private var engine
    @AppStorage("appearance") private var appearance = "system"

    var body: some View {
        TabView {
            Tab(tr("General"), systemImage: "gearshape") { general }
            Tab(tr("Export"), systemImage: "square.and.arrow.up") { export }
        }
        .scenePadding()
    }

    private var general: some View {
        let s = engine.s
        return Form {
            // As System Settings: each row its name on the left, its control on the right.
            Section(tr("Appearance")) {
                Picker(tr("Theme"), selection: $appearance) {
                    Text(tr("System")).tag("system")
                    Text(tr("Light")).tag("light")
                    Text(tr("Dark")).tag("dark")
                }
                BackgroundPicker().labelStyle(.titleOnly)
            }
            .pickerStyle(.segmented)
            Section(tr("LUT library")) {
                LabeledContent(tr("LUT folder")) {
                    HStack {
                        Text(s["lutFolder"].string ?? tr("No folder"))
                            .lineLimit(1).truncationMode(.middle).foregroundStyle(.secondary)
                        IconButton(tr("Choose folder"), systemImage: "folder") { engine.cmd("chooseFolder") }
                    }
                }
                Caption(tr("LUT files in this folder and its subfolders appear in the LUT browser."))
            }
            Section(tr("RAW development")) {
                Picker(selection: Binding(get: { s["quality"].int ?? 0 }, set: { engine.cmd("quality", ["i": $0]) })) {
                    ForEach(Array(engine.c["qualities"].strings.enumerated()), id: \.offset) { i, n in Text(n).tag(i) }
                } label: {
                    Text(tr("Preview while editing"))
                    Text(tr("Faster previews are softer while you drag. Automatic measures this computer's graphics card and keeps dragging smooth."))
                        .font(.caption).foregroundStyle(.secondary)
                }
                SwitchRow(title: tr("Sharpen the preview when you stop"),
                          subtitle: tr("Renders the full-quality frame after each change. Turn off on slower computers to keep editing responsive."),
                          on: s["refine"].bool) { engine.cmd("refine", ["on": $0]) }
                SwitchRow(title: tr("Open RAWs as in camera"), subtitle: tr("A RAW you have not edited yet starts from the camera's white balance and exposure."),
                          on: s["asInCameraOnOpen"].bool) { engine.cmd("asInCameraOnOpen", ["on": $0]) }
            }
            AiModels()
            #if os(iOS)
            // The Mac has its own panel for it, in the app's menu.
            Section(tr("About RawVibes")) {
                LabeledContent(tr("Version"), value: Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "")
                Link(destination: About.site) { LabeledContent(tr("Source code"), value: "GPL-3.0-or-later") }
                Caption(About.text)
            }
            #endif
        }
        .formStyle(.grouped)
    }

    private var export: some View {
        let pr = engine.s["prefs"]
        return Form {
            Section(tr("File name")) {
                SuffixField()
                Caption(tr("Exported photos are named after the original plus this suffix (_edit when empty)."))
            }
            Section(tr("Metadata")) {
                MetadataPolicy()
                Caption(engine.c["policies"][pr["policy"].int ?? 0]["hint"].string ?? "")
            }
            Section(tr("Author")) {
                ForEach([(tr("Creator"), "author"), (tr("Copyright"), "copyright"), (tr("Email"), "email"), (tr("Website"), "website")], id: \.1) { title, key in
                    LabeledContent(title) {
                        CommitField(title: title, value: pr[key].string ?? "", prompt: key == "copyright" ? "© {year} {creator}" : "") { engine.cmd("authorDefault", ["key": key, "text": $0]) }
                            .labelsHidden()
                            .multilineTextAlignment(.trailing)
                            #if os(iOS)
                            .keyboardType(key == "email" ? .emailAddress : key == "website" ? .URL : .default)
                            .textInputAutocapitalization(key == "author" ? .words : .never)
                            .autocorrectionDisabled()
                            #endif
                    }
                }
                Caption(tr("Written into every export whose photo leaves the field empty. In the copyright, {year} becomes the year the photo was taken and {creator} the creator."))
            }
        }
        .formStyle(.grouped)
    }
}

/// What an exported photo's name ends with (Preferences, the export sheet).
struct SuffixField: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        LabeledContent(tr("File name suffix")) {
            CommitField(title: tr("File name suffix"), value: engine.s["prefs"]["suffix"].string ?? "", prompt: "_edit") { engine.cmd("exportSuffix", ["text": $0]) }
                .labelsHidden()
                .multilineTextAlignment(.trailing)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
        }
    }
}

/// How much metadata exports carry (Preferences, the export sheet).
struct MetadataPolicy: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let policies = engine.c["policies"].array
        Picker(tr("Metadata in exported photos"), selection: Binding(get: { engine.s["prefs"]["policy"].int ?? 0 }, set: { engine.cmd("metaPolicy", ["tag": policies[$0]["tag"].string ?? ""]) })) {
            ForEach(Array(policies.enumerated()), id: \.offset) { i, p in Text(p["name"].string ?? "").tag(i) }
        }
    }
}

/// What RawVibes is, for the Mac's About panel and iPad's preferences.
enum About {
    static let site = URL(string: "https://github.com/NicoNex/RawVibes")!
    static var text: String { tr("RAW development, colour grading and 3D .cube LUT creation, GPU accelerated (Vulkan/Metal).") }
}

/// The AI networks downloaded, and how much room each takes: deleted to free it, downloaded again when next needed.
private struct AiModels: View {
    @Environment(Engine.self) private var engine
    @State private var deleting: JSON?

    var body: some View {
        let models = engine.s["models"].array
        Section(tr("AI models")) {
            ForEach(models, id: \.self) { m in
                LabeledContent {
                    IconButton(tr("Delete"), systemImage: "trash", role: .destructive) { deleting = m }
                        .buttonStyle(.borderless)
                } label: {
                    Text(m["name"].string ?? "")
                    Text(m["deblurs"].bool ? tr("Deblur") : tr("Masks"))
                    Text(Int64(m["bytes"].double ?? 0).formatted(.byteCount(style: .file)))
                }
            }
            if models.isEmpty { Caption(tr("No AI model downloaded.")) }
            Caption(tr("Downloaded the first time an AI mask or deblurring needs them. Deleted, they are downloaded again when needed."))
        }
        .onAppear { engine.cmd("models") }
        .confirmationDialog(tr("Delete {}?", deleting?["name"].string ?? ""), isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible, presenting: deleting) { m in
            Button(tr("Delete"), role: .destructive) { engine.cmd("removeModel", ["i": m["i"].int ?? -1]) }
        } message: { m in
            Text(Int64(m["bytes"].double ?? 0).formatted(.byteCount(style: .file)))
        }
    }
}

/// A text field that sends what is typed as it is, so none is lost when the field goes, and follows the editor otherwise.
struct CommitField: View {
    let title: String
    let value: String
    /// Shown while empty; the title by default, nothing where the title is already over the field.
    var prompt: String?
    /// Takes the keyboard each time this changes.
    var focusOn = 0
    let commit: (String) -> Void
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField(title, text: $text, prompt: Text(prompt ?? title))
            .focused($focused)
            .onAppear { text = value }
            .onChange(of: value) { if !focused { text = value } }
            // Also what the keyboard corrects as the field is left.
            .onChange(of: text) { if focused || text != value { commit(text) } }
            .onSubmit { commit(text) }
            .onChange(of: focusOn) { focused = true }
            // What the editor made of it: a name left empty is the default one.
            .onChange(of: focused) { if !focused { text = value } }
    }
}

/// The canvas's background: default, black or white.
struct BackgroundPicker: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        Picker(selection: Binding(get: { engine.s["prefs"]["background"].string ?? "default" }, set: { engine.cmd("background", ["name": $0]) })) {
            Text(tr("Default")).tag("default")
            Text(tr("Black")).tag("black")
            Text(tr("White")).tag("white")
        } label: {
            Label(tr("Preview background"), systemImage: "circle.lefthalf.filled")
        }
    }
}
