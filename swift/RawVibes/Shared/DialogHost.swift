import SwiftUI
import UniformTypeIdentifiers

/// The dialogs the editor asks for (`qt/qml/Dialogs.qml`): files and folders from the system's pickers,
/// confirmations and the preset's name as alerts. On iPadOS a save goes to the app's Exports folder,
/// then to the share sheet.
struct DialogHost: ViewModifier {
    @Environment(Engine.self) private var engine
    @State private var name = ""

    private var req: DialogRequest? { engine.dialog }

    private func cancel() {
        if let r = req { engine.answer(r.id, cancelled: true) }
    }

    private func shows(_ kinds: String...) -> Binding<Bool> {
        Binding(
            get: { req.map { kinds.contains($0.kind) } ?? false },
            set: { if !$0, req.map({ kinds.contains($0.kind) }) == true { cancel() } }
        )
    }

    func body(content: Content) -> some View {
        content
            .modifier(FilePicker(on: !engine.s["export"]["open"].bool && !engine.showPrefs))
            .alert(req?.options["title"].string ?? "", isPresented: shows("confirm")) {
                Button(tr("Cancel"), role: .cancel) { cancel() }
                Button(req?.options["action"].string ?? "OK", role: .destructive) { if let r = req { engine.answer(r.id) } }
            } message: {
                Text(req?.options["body"].string ?? "")
            }
            .alert(tr("Save Preset"), isPresented: shows("presetName")) {
                TextField(tr("Preset name"), text: $name)
                Button(tr("Cancel"), role: .cancel) { cancel() }
                Button(tr("Save")) {
                    guard let r = req else { return }
                    let n = name.trimmingCharacters(in: .whitespaces)
                    n.isEmpty ? engine.answer(r.id, cancelled: true) : engine.answer(r.id, name: n)
                }
            } message: {
                Text(tr("The grade is saved with all its settings and can be applied to any photo."))
            }
            .onChange(of: req?.id) {
                guard let r = req else { return }
                if r.kind == "presetName" { name = r.options["name"].string ?? "" }
                if r.kind == "save" { save(r) }
            }
            .sheet(item: Binding(get: { engine.exported.map(Shared.init) }, set: { engine.exported = $0?.url })) { file in
                ShareFile(url: file.url)
            }
    }

    private func save(_ r: DialogRequest) {
        let name = r.options["name"].string ?? "export"
        #if os(macOS)
        let panel = NSSavePanel()
        panel.title = r.options["title"].string ?? ""
        panel.nameFieldStringValue = name
        if let folder = r.options["folder"].string { panel.directoryURL = URL(filePath: folder) }
        panel.canCreateDirectories = true
        panel.begin { response in
            if response == .OK, let url = panel.url { engine.answer(r.id, paths: [url]) } else { engine.answer(r.id, cancelled: true) }
        }
        #else
        // Into the app's own folder, never over an earlier export; Rust says when it is written (`written`), then the share sheet.
        engine.answer(r.id, paths: [Access.freeURL(in: Access.ownFolder("Exports"), name: name)])
        #endif
    }
}

/// The system's picker for the files or the folder the editor asks for. On the root view, and on each sheet that may
/// ask for one: a view under a sheet cannot present it.
struct FilePicker: ViewModifier {
    @Environment(Engine.self) private var engine
    /// Nothing covers this view.
    var on = true

    private var req: DialogRequest? { engine.dialog }

    /// The types a request's filters name ("Photos and RAWs (*.cr2 *.jpg …)"); anything when none.
    private func types(_ r: DialogRequest?) -> [UTType] {
        guard let r else { return [.item] }
        if r.kind == "folder" { return [.folder] }
        let exts = r.options["filters"].strings
            .flatMap { f in f.split(separator: "(").last?.split(separator: " ") ?? [] }
            .map { $0.replacingOccurrences(of: "*.", with: "").replacingOccurrences(of: ")", with: "").lowercased() }
        let found = Set(exts).compactMap { UTType(filenameExtension: $0) }
        return found.isEmpty ? [.item] : found
    }

    func body(content: Content) -> some View {
        content
            .fileImporter(
                // Answered by the picker's callbacks only: it closes (false) before its completion runs.
                isPresented: Binding(get: { on && req.map { ["open", "openMany", "folder"].contains($0.kind) } ?? false }, set: { _ in }),
                allowedContentTypes: types(req),
                allowsMultipleSelection: req?.kind == "openMany"
            ) { result in
                guard let r = req else { return }
                switch result {
                case .success(let urls): engine.answer(r.id, paths: urls)
                case .failure: engine.answer(r.id, cancelled: true)
                }
            } onCancellation: {
                if let r = req { engine.answer(r.id, cancelled: true) }
            }
            .fileDialogDefaultDirectory(req?.options["folder"].string.map { URL(filePath: $0) })
    }
}

private struct Shared: Identifiable {
    let url: URL
    var id: URL { url }
}

/// A written file: share it (to Photos, AirDrop, another app), or find it in the Files app.
private struct ShareFile: View {
    let url: URL
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 18) {
            Image(systemName: "checkmark.circle.fill")
                .font(.system(size: 48))
                .foregroundStyle(.green)
                .symbolEffect(.bounce, options: .nonRepeating)
            Text(url.lastPathComponent).font(.headline).lineLimit(2).multilineTextAlignment(.center)
            Text(tr("Saved in RawVibes › Exports, in the Files app.")).font(.callout).foregroundStyle(.secondary)
            HStack {
                Button(tr("Done")) { dismiss() }.buttonStyle(.bordered)
                ShareLink(item: url) { Label(tr("Share"), systemImage: "square.and.arrow.up") }
                    .buttonStyle(.borderedProminent)
            }
        }
        .padding(28)
        .presentationDetents([.medium])
    }
}
