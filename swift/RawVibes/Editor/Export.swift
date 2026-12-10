import SwiftUI

/// Export: the photo, or a LUT of the grade (`Main.qml` export menu, `LutMenu.qml`); in the LUT Lab, the Lab's LUT.
struct ExportMenu: View {
    @Environment(Engine.self) private var engine

    var body: some View {
        let s = engine.s
        let lab = s["tab"].string == "lab"
        Menu {
            if !lab {
                ForEach(engine.c["formats"].array, id: \.self["tag"].key) { f in
                    Button((f["name"].string ?? "") + "…") { engine.cmd("exportPhoto", ["format": f["tag"].key]) }
                }
                Divider()
            }
            LutFormats(what: lab ? "lab" : "grade")
            if !lab {
                Divider()
                Button(tr("HALD identity · .png") + "…") { engine.cmd("exportLut", ["format": "png", "size": 64, "what": "identity"]) }
            }
        } label: {
            Label(tr("Export"), systemImage: "square.and.arrow.up")
        } primaryAction: {
            if lab {
                engine.cmd("exportLut", ["format": "cube", "size": 33, "what": "lab"])
            } else {
                engine.cmd("exportPhoto")
            }
        }
        .disabled(lab ? s["lab"].array.isEmpty : !s["hasSource"].bool)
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
                    if !busy { Button(tr("Cancel")) { engine.cmd("exportClosed") } }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(busy ? tr("Stop") : tr("Export…")) { engine.cmd("exportGo") }
                        .buttonStyle(.glassProminent)
                }
            }
            .animation(.smooth, value: busy)
        }
        .frame(minWidth: 440, minHeight: 380)
        .presentationDetents([.medium, .large])
        .interactiveDismissDisabled(busy)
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
                        Button(tr("Apply"), systemImage: "wand.and.stars") { engine.cmd("presetApply", ["path": p["path"].key]) }
                        Button(tr("Remove"), systemImage: "trash", role: .destructive) { engine.cmd("presetDelete", ["path": p["path"].key]) }
                    } primaryAction: {
                        engine.cmd("presetApply", ["path": p["path"].key])
                    }
                }
            }
            Divider()
            Button(tr("Save Current Grade…"), systemImage: "plus.square.on.square") { engine.cmd("presetSave") }
            Button(tr("Import…"), systemImage: "square.and.arrow.down") { engine.cmd("presetImport") }
            Button(tr("Export…"), systemImage: "square.and.arrow.up") { engine.cmd("presetExport") }
        } label: {
            Label(tr("Presets"), systemImage: "wand.and.stars")
        }
    }
}
