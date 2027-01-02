#if os(iOS)
import Photos
import SwiftUI

/// What an export wrote (iPadOS): what it is, where it is, and where else it can go. It is in the app's own folder
/// already, so closing this loses nothing.
struct ExportedView: View {
    let url: URL
    @Environment(Engine.self) private var engine
    @Environment(\.openURL) private var openURL
    @State private var choosing = false
    @State private var saving = Saving.no

    private enum Saving: Equatable { case no, busy, done, failed(String) }

    private enum Kind { case folder, lut, preset, photo }
    private let kind: Kind

    init(url: URL) {
        self.url = url
        kind = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true ? .folder
            : LutImport.isLut(url.lastPathComponent) ? .lut
            : url.pathExtension.lowercased() == "json" ? .preset : .photo
    }

    private var title: String {
        switch kind {
        case .folder: tr("Photos exported")
        case .lut: tr("LUT exported")
        case .preset: tr("Preset exported")
        case .photo: tr("Photo exported")
        }
    }

    private var icon: String {
        switch kind {
        case .folder: "folder.fill"
        case .lut: "cube.fill"
        case .preset: "camera.filters"
        case .photo: "photo.fill"
        }
    }

    /// The folder it is in, as the Files app names it.
    private var place: String {
        let dir = kind == .folder ? url : url.deletingLastPathComponent()
        let (own, path) = (URL.documentsDirectory.resolvingSymlinksInPath().path, dir.resolvingSymlinksInPath().path)
        guard path.hasPrefix(own) else { return dir.lastPathComponent }
        let inside = path.dropFirst(own.count).split(separator: "/").map(String.init)
        return ([tr("On My iPad"), "RawVibes"] + inside).joined(separator: " › ")
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    VStack(spacing: 10) {
                        Image(systemName: icon).font(.system(size: 48)).foregroundStyle(.tint).accessibilityHidden(true)
                        Text(url.lastPathComponent).font(.headline).multilineTextAlignment(.center)
                        Label(place, systemImage: "folder").font(.callout).foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 8)
                }
                Section {
                    if kind == .photo {
                        Button(action: savePhoto) {
                            switch saving {
                            case .busy: Label { Text(tr("Save to Photos")) } icon: { ProgressView() }
                            case .done: Label(tr("Saved to Photos"), systemImage: "checkmark")
                            default: Label(tr("Save to Photos"), systemImage: "photo.badge.arrow.down")
                            }
                        }
                        .disabled(saving == .busy || saving == .done)
                    }
                    if kind != .folder {
                        Button(tr("Save a copy to…"), systemImage: "folder.badge.plus") { choosing = true }
                        ShareLink(item: url) { Label(tr("Share…"), systemImage: "square.and.arrow.up") }
                    }
                    Button(tr("Show in Files"), systemImage: "arrow.up.forward.app", action: show)
                } footer: {
                    if case .failed(let why) = saving {
                        Text(why).foregroundStyle(.red)
                    } else if kind == .lut {
                        Text(tr("To load it on a camera, save a copy to its memory card."))
                    }
                }
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button(tr("Done")) { engine.exported = nil } } }
        }
        .presentationDetents([.medium, .large])
        .sheet(isPresented: $choosing) { SaveCopy(url: url).ignoresSafeArea() }
    }

    /// The Files app, at the folder.
    private func show() {
        var at = URLComponents()
        at.scheme = "shareddocuments"
        at.host = ""
        at.path = (kind == .folder ? url : url.deletingLastPathComponent()).path
        if let to = at.url { openURL(to) }
    }

    private func savePhoto() {
        saving = .busy
        let url = url
        Task {
            guard await PHPhotoLibrary.requestAuthorization(for: .addOnly) == .authorized else {
                saving = .failed(tr("RawVibes may not add to Photos: allow it in Settings › Apps › RawVibes."))
                return
            }
            do {
                try await Self.add(url)
                saving = .done
            } catch {
                saving = .failed(error.localizedDescription)
            }
        }
    }

    /// The file itself, not a picture decoded from it: HDR, profile and metadata stay. Off the main actor: Photos runs the
    /// block on a queue of its own.
    nonisolated private static func add(_ url: URL) async throws {
        try await PHPhotoLibrary.shared().performChanges {
            PHAssetCreationRequest.forAsset().addResource(with: .photo, fileURL: url, options: nil)
        }
    }
}

/// The system's picker of where a copy goes: iCloud Drive, a memory card, another app's folder.
private struct SaveCopy: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        UIDocumentPickerViewController(forExporting: [url], asCopy: true)
    }
    func updateUIViewController(_ picker: UIDocumentPickerViewController, context: Context) {}
}
#endif
