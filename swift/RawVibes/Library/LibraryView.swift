import PhotosUI
import SwiftUI

/// A folder's photos, to pick the ones to edit: a grid, or one photo large (`qt/qml/Library.qml`).
struct LibraryView: View {
    @Environment(Engine.self) private var engine

    @AppStorage("libraryTile") private var tile: Double = 210
    private static let sizes: [Double] = [120, 160, 210, 270, 340]

    /// The next tile size up or down.
    private func resize(_ by: Int) {
        let at = Self.sizes.firstIndex { $0 >= tile } ?? Self.sizes.count - 1
        withAnimation(.smooth) { tile = Self.sizes[min(max(at + by, 0), Self.sizes.count - 1)] }
    }
    private var lib: JSON { engine.library }
    private var started: Bool { !lib["dir"].isNull }

    func act(_ a: Any) { engine.cmd("library", ["act": a]) }

    var body: some View {
        NavigationStack {
            Group {
                if !started {
                    Welcome(act: act)
                } else if !lib["large"].isNull {
                    LargePhoto(large: lib["large"], count: engine.libraryPhotos.count, act: act)
                        .transition(.opacity.combined(with: .scale(scale: 0.98)))
                } else {
                    LibraryGrid(act: act, tile: tile)
                }
            }
            .animation(.smooth(duration: 0.3), value: lib["large"]["at"])
            .navigationTitle(lib["crumbs"].array.last?["name"].string ?? "RawVibes")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .navigationSubtitle(started ? lib["count"].string ?? "" : "")
            .toolbar { if started { toolbar } }
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            Button(tr("Folder above"), systemImage: "chevron.backward") { act("Up") }
                .disabled(lib["crumbs"].array.count < 2)
                .keyboardShortcut(.upArrow, modifiers: .option)
            Menu {
                ForEach(Array(lib["crumbs"].array.enumerated().reversed()), id: \.offset) { _, c in
                    Button(c["name"].string ?? "", systemImage: "folder") { act(["Open": c["path"].string ?? ""]) }
                }
                Divider()
                Button(tr("Open Folder…"), systemImage: "folder.badge.plus") { engine.cmd("libraryChoose") }
            } label: {
                Label(tr("Open Folder…"), systemImage: "folder")
            }
            .keyboardShortcut("o")
            ImportFromPhotos()
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Menu {
                Picker(tr("Show"), selection: Binding(get: { lib["order"]["kind"].string ?? "All" }, set: { act(["Kind": $0]) })) {
                    ForEach(engine.c["libraryKinds"].array, id: \.self["key"].key) { k in Text(k["name"].string ?? "").tag(k["key"].key) }
                }
                Picker(tr("Sort by"), selection: Binding(get: { lib["order"]["sort"].string ?? "Name" }, set: { act(["Sort": $0]) })) {
                    ForEach(engine.c["librarySorts"].array, id: \.self["key"].key) { k in Text(k["name"].string ?? "").tag(k["key"].key) }
                }
                Toggle(tr("Descending"), isOn: Binding(get: { lib["order"]["descending"].bool }, set: { act(["Descending": $0]) }))
                Divider()
                Button(tr("Read the folder again"), systemImage: "arrow.clockwise") { act("Reload") }
            } label: {
                Label(tr("Sort by"), systemImage: "arrow.up.arrow.down")
            }
            Menu {
                Button(tr("Select all"), systemImage: "checkmark.circle") { act("All") }
                    .keyboardShortcut("a")
                Button(tr("Select none"), systemImage: "circle") { act("Clear") }
                    .disabled((lib["selected"].int ?? 0) == 0)
            } label: {
                Label(tr("Select"), systemImage: "checkmark.circle")
            }
        }
        // Photos' zoom: smaller or larger tiles.
        ToolbarItem(placement: .primaryAction) {
            ControlGroup {
                Button(tr("Smaller"), systemImage: "minus.magnifyingglass") { resize(-1) }
                    .disabled(tile <= Self.sizes.first!)
                    .keyboardShortcut("-")
                Button(tr("Larger"), systemImage: "plus.magnifyingglass") { resize(1) }
                    .disabled(tile >= Self.sizes.last!)
                    .keyboardShortcut("+")
            }
        }
        ToolbarSpacer(.fixed, placement: .primaryAction)
        ToolbarItem(placement: .primaryAction) {
            Button(lib["editLabel"].string ?? tr("Edit")) { engine.cmd("libraryEdit") }
                .buttonStyle(.glassProminent)
                .disabled((lib["chosen"].int ?? 0) == 0)
                .keyboardShortcut(.return, modifiers: .command)
        }
    }
}

/// No folder yet: which one, or the last session's photos.
private struct Welcome: View {
    @Environment(Engine.self) private var engine
    let act: (Any) -> Void

    var body: some View {
        let lib = engine.library
        VStack(spacing: 20) {
            Image(systemName: "photo.stack")
                .font(.system(size: 64, weight: .light))
                .foregroundStyle(.tint)
                .symbolEffect(.breathe, options: .nonRepeating)
            Text(tr("Which folder?")).font(.largeTitle.bold())
            Text(tr("Choose a folder, then the photos in it to edit."))
                .foregroundStyle(.secondary)
            GlassEffectContainer(spacing: 12) {
                VStack(spacing: 12) {
                    Button(tr("Open Folder…"), systemImage: "folder") { engine.cmd("libraryChoose") }
                        .buttonStyle(.glassProminent)
                        .controlSize(.large)
                    if let last = lib["last"]["label"].string {
                        Button(last, systemImage: "clock.arrow.circlepath") { act(["Open": lib["last"]["path"].string ?? ""]) }
                            .buttonStyle(.glass)
                    }
                    if let session = lib["session"].string {
                        Button(session, systemImage: "photo.on.rectangle") { engine.cmd("librarySession") }
                            .buttonStyle(.glass)
                    }
                    ImportFromPhotos(prominent: true)
                }
            }
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// The folders under this one, then its photos; only those in sight are read.
private struct LibraryGrid: View {
    @Environment(Engine.self) private var engine
    let act: (Any) -> Void
    let tile: Double
    /// The photos on screen, by place: their range tells the editor which thumbnails to read.
    @State private var inSight = Set<Int>()
    @State private var seenSent = (0, 0)

    var body: some View {
        let lib = engine.library
        let picked = Set(lib["picked"].array.compactMap(\.int))
        let folders = lib["folders"].array
        let photos = engine.libraryPhotos
        ScrollViewReader { proxy in
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: tile), spacing: 16)], spacing: 20) {
                    // By path: the photos' places (0, 1, …) are their ids, for scrolling to them.
                    ForEach(folders, id: \.self["path"].key) { f in
                        FolderTile(name: f["name"].string ?? "", path: f["path"].string ?? "") { act(["Open": f["path"].string ?? ""]) }
                    }
                    ForEach(Array(photos.enumerated()), id: \.element["id"].key) { i, p in
                        PhotoTile(
                            id: p["id"].key, name: p["name"].string ?? "", rating: p["rating"].int ?? 0,
                            picked: picked.contains(i),
                            open: { act(["Preview": i]) },
                            toggle: { range in act(range ? ["Range": i] : ["Toggle": i]) },
                            rate: { n in engine.cmd("libraryRate", ["at": i, "n": n, "toggle": true]) }
                        )
                        .id(i)
                        .onAppear { inSight.insert(i); sendSeen() }
                        .onDisappear { inSight.remove(i); sendSeen() }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 12)
            }
            .overlay {
                if lib["loading"].bool && photos.isEmpty {
                    ProgressView().controlSize(.large)
                } else if photos.isEmpty && folders.isEmpty {
                    ContentUnavailableView(
                        lib["error"].isNull ? tr("No photos here") : tr("Cannot read this folder"),
                        systemImage: "photo.on.rectangle.angled",
                        description: Text(lib["error"].string ?? "")
                    )
                }
            }
            // The photo last seen large, or in the editor.
            .onChange(of: lib["reveal"][1].int) {
                guard let at = lib["reveal"][0].int else { return }
                withAnimation(.smooth) { proxy.scrollTo(at, anchor: .center) }
            }
        }
    }

    /// What is in sight, a few rows more on either side; sent only when it changes.
    private func sendSeen() {
        guard let lo = inSight.min(), let hi = inSight.max() else { return }
        let range = (max(0, lo - 12), hi + 12)
        guard range != seenSent else { return }
        seenSent = range
        engine.cmd("librarySeen", ["from": range.0, "to": range.1])
    }
}

private struct FolderTile: View {
    let name: String
    let path: String
    let open: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: open) {
            VStack(spacing: 6) {
                icon
                    .frame(maxWidth: .infinity)
                    .aspectRatio(3 / 2, contentMode: .fit)
                    .padding(8)
                    .background(.fill.quaternary.opacity(hover ? 1 : 0), in: .rect(cornerRadius: Tile.radius))
                Text(name).font(.callout).lineLimit(1).truncationMode(.middle)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help(path)
    }

    #if os(macOS)
    /// Read once per folder, not on every hover or redraw.
    private static var icons: [String: NSImage] = [:]
    private static func icon(_ path: String) -> NSImage {
        if let i = icons[path] { return i }
        let i = NSWorkspace.shared.icon(forFile: path)
        icons[path] = i
        return i
    }
    #endif

    /// The Finder's icon for this folder (its own, if it has one); the symbol on iPad.
    @ViewBuilder private var icon: some View {
        #if os(macOS)
        Image(nsImage: Self.icon(path)).resizable().scaledToFit()
        #else
        Image(systemName: "folder.fill").resizable().scaledToFit().foregroundStyle(.tint).padding(12)
        #endif
    }
}

enum Tile {
    #if os(macOS)
    static let radius: CGFloat = 8
    #else
    static let radius: CGFloat = 14
    #endif
}

/// A photo of the grid: its thumbnail (only it redraws when it arrives), name, stars, and selection.
private struct PhotoTile: View {
    let id: String
    let name: String
    let rating: Int
    let picked: Bool
    let open: () -> Void
    let toggle: (_ range: Bool) -> Void
    let rate: (Int) -> Void
    @State private var hover = false
    #if os(macOS)
    private static let hovers = true, starHit: CGFloat = 14
    #else
    private static let hovers = false, starHit: CGFloat = 22
    #endif

    var body: some View {
        VStack(spacing: 6) {
            Color.clear
                .aspectRatio(3 / 2, contentMode: .fit)
                .overlay { FrameImage(frame: Engine.shared.frame("small/\(id)"), contentMode: .fill) }
                .background(.fill.quaternary)
                .clipShape(.rect(cornerRadius: Tile.radius))
                .overlay {
                    RoundedRectangle(cornerRadius: Tile.radius)
                        .strokeBorder(picked ? Color.accentColor : Color.primary.opacity(hover ? 0.25 : 0.08), lineWidth: picked ? 3 : 1)
                }
                .shadow(color: .black.opacity(hover ? 0.35 : 0.18), radius: hover ? 8 : 3, y: hover ? 4 : 1)
                .overlay(alignment: .topTrailing) {
                    PickCircle(picked: picked) { toggle(false) }
                }
                .scaleEffect(picked ? 0.96 : 1)
                .animation(.spring(duration: 0.25, bounce: 0.3), value: picked)
                .contentShape(.rect(cornerRadius: Tile.radius))
                .onTapGesture(count: 1) {
                    #if os(macOS)
                    if NSEvent.modifierFlags.contains(.shift) { return toggle(true) }
                    if NSEvent.modifierFlags.contains(.command) { return toggle(false) }
                    #endif
                    open()
                }
            VStack(spacing: 2) {
                // Selected as in the Finder: the name on the accent colour.
                Text(name).font(.footnote).lineLimit(1).truncationMode(.middle)
                    .padding(.horizontal, 6).padding(.vertical, 1)
                    .foregroundStyle(picked ? Color.white : .primary)
                    .background(picked ? Color.accentColor : .clear, in: .rect(cornerRadius: 4))
                // Stars once given, or to give them under the pointer (always on iPad).
                Stars(rating: rating, size: 10, hit: Self.starHit, rate: rate)
                    .opacity(rating > 0 || hover || !Self.hovers ? 1 : 0)
            }
            .frame(maxWidth: .infinity)
        }
        .onHover { hover = $0 }
        .animation(.easeOut(duration: 0.15), value: hover)
        .contextMenu {
            Button(picked ? tr("Select none") : tr("Select"), systemImage: picked ? "circle" : "checkmark.circle") { toggle(false) }
            Menu(tr("Stars")) {
                ForEach(0...5, id: \.self) { n in
                    Button(n == 0 ? tr("No stars") : String(repeating: "★", count: n)) { if n != rating { rate(n == 0 ? rating : n) } }
                }
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(name + (picked ? ", " + tr("Selected") : ""))
    }
}

/// One photo, large: swipe or arrows for the next, stars and selection under it.
private struct LargePhoto: View {
    @Environment(Engine.self) private var engine
    let large: JSON
    let count: Int
    let act: (Any) -> Void
    @State private var swipe: CGFloat = 0
    @FocusState private var focused: Bool

    var body: some View {
        let at = large["at"].int ?? 0
        let id = large["id"].key
        let picked = large["picked"].bool
        ZStack {
            ZStack {
                FrameImage(frame: engine.frame("small/\(id)"))
                FrameImage(frame: engine.frame("large/\(id)"))
            }
            .overlay {
                if picked {
                    RoundedRectangle(cornerRadius: 6).strokeBorder(Color.accentColor, lineWidth: 4)
                }
            }
            .padding(.horizontal, 24)
            .padding(.top, 12)
            .padding(.bottom, 110)
            .offset(x: swipe)
            .gesture(
                DragGesture(minimumDistance: 20)
                    .onChanged { swipe = $0.translation.width * 0.6 }
                    .onEnded { v in
                        let step = v.predictedEndTranslation.width < -120 ? 1 : v.predictedEndTranslation.width > 120 ? -1 : 0
                        if step != 0, at + step >= 0, at + step < count { act(["Step": step]) }
                        withAnimation(.spring(duration: 0.3)) { swipe = 0 }
                    }
            )
            .onTapGesture(count: 2) { act("ToggleShown") }

            VStack {
                Spacer()
                Text(large["shot"].string ?? "")
                    .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                GlassEffectContainer(spacing: 16) {
                    HStack(spacing: 16) {
                        Button(tr("Grid"), systemImage: "square.grid.2x2") { act(["Preview": NSNull()]) }
                            .keyboardShortcut(.escape, modifiers: [])
                        Button(tr("Previous photo"), systemImage: "chevron.left") { act(["Step": -1]) }
                            .labelStyle(.iconOnly).disabled(at == 0)
                            .keyboardShortcut(.leftArrow, modifiers: [])
                        Text("\(large["name"].string ?? "")   \(at + 1) / \(count)")
                            .font(.callout.monospacedDigit()).lineLimit(1)
                        Button(tr("Next photo"), systemImage: "chevron.right") { act(["Step": 1]) }
                            .labelStyle(.iconOnly).disabled(at + 1 >= count)
                            .keyboardShortcut(.rightArrow, modifiers: [])
                        Stars(rating: large["rating"].int ?? 0) { n in engine.cmd("libraryRate", ["at": at, "n": n, "toggle": true]) }
                        Button(picked ? tr("Selected") : tr("Select"), systemImage: picked ? "checkmark.circle.fill" : "plus.circle") { act("ToggleShown") }
                            .keyboardShortcut(.space, modifiers: [])
                            .foregroundStyle(picked ? Color.accentColor : .white)
                    }
                    .buttonStyle(.borderless)
                    .foregroundStyle(.white)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 10)
                    .glassEffect(.regular, in: .capsule)
                }
                .padding(.bottom, 20)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.black.opacity(0.92))
        // Always on black: dark controls and text, whatever the system's appearance.
        .environment(\.colorScheme, .dark)
        // Focused, for 0-5 to rate it.
        .focusable()
        .focusEffectDisabled()
        .focused($focused)
        .onAppear { focused = true }
        .onKeyPress(characters: .decimalDigits) { k in
            guard let n = Int(k.characters), n <= 5 else { return .ignored }
            engine.cmd("libraryRate", ["at": at, "n": n, "toggle": false])
            return .handled
        }
    }
}

/// Photos from the Photos library (iPadOS): copied into the app's folder, which the library then shows.
struct ImportFromPhotos: View {
    #if os(iOS)
    @Environment(Engine.self) private var engine
    var prominent = false
    @State private var items: [PhotosPickerItem] = []
    @State private var importing = false

    var body: some View {
        PhotosPicker(selection: $items, matching: .images, preferredItemEncoding: .current) {
            Label(tr("Import from Photos"), systemImage: importing ? "arrow.down.circle" : "photo.badge.plus")
                .symbolEffect(.pulse, isActive: importing)
        }
        .buttonStyle(.glass)
        .controlSize(prominent ? .large : .regular)
        .onChange(of: items) {
            guard !items.isEmpty else { return }
            let picked = items
            items = []
            importing = true
            Task {
                let dir = Access.ownFolder("Imported")
                for item in picked {
                    _ = try? await item.loadTransferable(type: PickedFile.self)
                }
                importing = false
                engine.cmd("library", ["act": ["Open": dir.path]])
            }
        }
    }
    #else
    var prominent = false
    var body: some View { EmptyView() }
    #endif
}

#if os(iOS)
/// A photo of the Photos library as its original file: the RAW of a RAW (or RAW + JPEG), else the image.
nonisolated struct PickedFile: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .rawImage) { PickedFile(url: try copy($0.file)) }
        FileRepresentation(importedContentType: .image) { PickedFile(url: try copy($0.file)) }
    }

    /// Into Documents/Imported, under a name not taken yet.
    static func copy(_ file: URL) throws -> URL {
        let dir = Access.ownFolder("Imported")
        let (stem, ext) = (file.deletingPathExtension().lastPathComponent, file.pathExtension)
        var dest = dir.appending(path: file.lastPathComponent)
        var n = 1
        while FileManager.default.fileExists(atPath: dest.path) {
            n += 1
            dest = dir.appending(path: "\(stem) \(n).\(ext)")
        }
        try FileManager.default.copyItem(at: file, to: dest)
        return dest
    }
}
#endif
