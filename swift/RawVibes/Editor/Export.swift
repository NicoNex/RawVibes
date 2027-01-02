import SwiftUI

extension Engine {
    var inLab: Bool { s["tab"].string == "lab" }
    var canExport: Bool { inLab ? !s["lab"].array.isEmpty : s["hasSource"].bool }

    /// What Export does by itself: the photo, or in the LUT Lab the Lab's LUT.
    func export() {
        if inLab {
            cmd("exportLut", ["format": "cube", "size": 33, "what": "lab"])
        } else {
            cmd("exportPhoto")
        }
    }
}

/// Export: the photo, or a LUT of the grade (`Main.qml` export menu, `LutMenu.qml`); in the LUT Lab, the Lab's LUT.
/// While a photo is exported out of sight, how far it is, and its sheet back.
struct ExportMenu: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let s = engine.s
        if s["export"]["busy"].bool {
            Button { engine.cmd("exportPhoto") } label: {
                Label {
                    Text(tr("Exporting…"))
                } icon: {
                    ProgressView(value: s["export"]["progress"].double ?? 0).progressViewStyle(.circular).controlSize(.small)
                }
            }
            .help(tr("Exporting…"))
        } else {
            menu
                .help(tr("Export"))
                .disabled(!engine.canExport)
        }
    }

    private var menu: some View {
        #if os(iOS)
        // A tap opens it: with a first action of its own, the LUTs were behind a long press nobody finds.
        Menu { items } label: { label }
            .buttonStyle(.borderedProminent)
        #else
        Menu { items } label: { label } primaryAction: { engine.export() }
        #endif
    }

    private var label: some View { Label(tr("Export"), systemImage: "square.and.arrow.up") }

    @ViewBuilder private var items: some View {
        if engine.inLab {
            LutFormats(what: "lab")
        } else {
            Section(tr("Photo")) {
                ForEach(engine.c["formats"].array, id: \.self["tag"].key) { f in
                    Button((f["name"].string ?? "") + "…") { engine.cmd("exportPhoto", ["format": f["tag"].key]) }
                }
            }
            Section(tr("The grade as a LUT")) { LutFormats(what: "grade") }
            Section { Button(tr("HALD identity · .png") + "…") { engine.cmd("exportLut", ["format": "png", "size": 64, "what": "identity"]) } }
        }
    }
}

/// The LUT formats a grade (or the LUT Lab) exports to.
struct LutFormats: View {
    @Environment(Engine.self) private var engine
    let what: String

    var body: some View {
        item(tr("33³ .cube · cameras and monitors"), "cube", 33)
        item(tr("65³ .cube · grading and editing"), "cube", 65)
        item(tr("129³ .cube · maximum precision"), "cube", 129)
        Divider()
        item(tr("Panasonic VLT · 17³ .vlt"), "vlt", 17)
        item(tr("HALD CLUT · 64³ .png"), "png", 64)
    }

    private func item(_ title: String, _ format: String, _ size: Int) -> some View {
        Button(title + "…") { engine.cmd("exportLut", ["format": format, "size": size, "what": what]) }
    }
}

/// Export Photo (`ExportDialog.qml`): full resolution of the crop, with every edit; one photo or every one
/// the filmstrip shows.
struct ExportSheet: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let e = engine.s["export"]
        let formats = engine.c["formats"].array
        let fi = formats.firstIndex { $0["tag"].string == e["format"].string } ?? 0
        let fmt = engine.c["formats"][fi]
        let busy = e["busy"].bool
        let settings = { (format: String, quality: Int, all: Bool) in
            engine.cmd("exportSettings", ["format": format, "quality": quality, "all": all])
        }
        NavigationStack {
            Form {
                Section {
                    Picker(tr("Format"), selection: Binding(get: { fi }, set: { settings(formats[$0]["tag"].key, e["quality"].int ?? 90, e["all"].bool) })) {
                        ForEach(Array(formats.enumerated()), id: \.offset) { i, f in Text(f["name"].string ?? "").tag(i) }
                    }
                    if fmt["lossy"].bool {
                        LabeledContent(tr("Quality")) {
                            HStack {
                                // Continuous (a step draws a hundred ticks on the Mac), rounded and sent only when the number changes.
                                Slider(value: Binding(get: { Double(e["quality"].int ?? 90) }, set: { v in
                                    let q = Int(v.rounded())
                                    if q != e["quality"].int { settings(e["format"].key, q, e["all"].bool) }
                                }), in: 1...100)
                                Text("\(e["quality"].int ?? 90)").monospacedDigit().frame(width: 34, alignment: .trailing)
                            }
                        }
                    }
                    if fmt["hdr"].bool {
                        LabeledContent(tr("HDR headroom"), value: e["headroom"].string ?? "")
                    }
                    LabeledContent(tr("Size"), value: e["size"].string ?? "")
                    LabeledContent(tr("File size"), value: e["estimate"].string ?? "…")
                } footer: {
                    Text(tr("Full resolution of the crop, with every edit, in sRGB."))
                }
                .disabled(busy)
                Section {
                    SuffixField()
                    MetadataPolicy()
                }
                .disabled(busy)
                if (e["roll"].int ?? 0) > 1 {
                    Section {
                        Toggle(isOn: Binding(get: { e["all"].bool }, set: { settings(e["format"].key, e["quality"].int ?? 90, $0) })) {
                            Text(tr("All photos in the filmstrip"))
                            Text(e["allSubtitle"].string ?? "")
                        }
                    }
                    .disabled(busy)
                }
                if busy {
                    Section {
                        ProgressView(value: e["progress"].double ?? 0) {
                            Text(e["step"].string ?? ((e["progress"].double ?? 0) > 0.95 ? tr("Saving…") : tr("Developing…")))
                        }
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(tr("Export Photo"))
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if !busy {
                        Button(tr("Cancel")) { engine.cmd("exportClosed") }
                    } else if !e["all"].bool {
                        // Several go through the editor itself, one after the other: no working there meanwhile.
                        Button(tr("Continue in the background")) { engine.cmd("exportHidden") }
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    #if os(iOS)
                    // No dialog follows on iPad, as the ellipsis would say, unless a folder for several photos.
                    let go = e["all"].bool ? tr("Export…") : tr("Export")
                    #else
                    let go = tr("Export…")
                    #endif
                    Button(busy ? tr("Stop") : go) { engine.cmd("exportGo") }
                }
            }
            .animation(.smooth, value: busy)
        }
        .frame(minWidth: 440, minHeight: 460)
        .presentationDetents([.large])
        .interactiveDismissDisabled(busy)
    }
}

/// The export's sheet and, on iPadOS, what it wrote: one sheet, as two in a row lose the second, asked for while the
/// first still closes. On the root: an export sent to the background may end in the library.
struct ExportSheets: ViewModifier {
    @Environment(Engine.self) private var engine

    func body(content: Content) -> some View {
        content.sheet(isPresented: Binding(get: { engine.exported != nil || engine.s["export"]["open"].bool }, set: { if !$0 { close() } })) {
            #if os(iOS)
            if let url = engine.exported {
                ExportedView(url: url)
            } else {
                ExportSheet().modifier(FilePicker())
            }
            #else
            ExportSheet().modifier(FilePicker())
            #endif
        }
    }

    private func close() {
        if engine.exported != nil { engine.exported = nil } else { engine.cmd("exportClosed") }
    }
}

/// Presets (`Presets.qml`): saved grades to apply to any photo.
struct PresetsMenu: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let presets = engine.s["presets"].array
        Menu {
            Section(tr("Presets")) {
                if presets.isEmpty {
                    Text(tr("No presets yet. Save the current grade to reuse it on other photos."))
                }
                ForEach(presets, id: \.self["path"].key) { p in
                    Menu(p["name"].string ?? "") {
                        Button(tr("Apply"), systemImage: "checkmark") { engine.cmd("presetApply", ["path": p["path"].key]) }
                        Button(tr("Remove"), systemImage: "trash", role: .destructive) { engine.cmd("presetDelete", ["path": p["path"].key]) }
                    } primaryAction: {
                        engine.cmd("presetApply", ["path": p["path"].key])
                    }
                }
            }
            Divider()
            Button(tr("Save Current Grade…"), systemImage: "plus") { engine.cmd("presetSave") }
            Button(tr("Import…"), systemImage: "square.and.arrow.down") { engine.cmd("presetImport") }
            Button(tr("Export…"), systemImage: "square.and.arrow.up") { engine.cmd("presetExport") }
        } label: {
            Label(tr("Presets"), systemImage: "camera.filters")
        }
        .help(tr("Presets"))
    }
}
