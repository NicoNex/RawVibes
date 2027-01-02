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
            // Not on the toolbar menus' items: the Mac hears those only while their menu is open.
            .background {
                if started {
                    Group {
                        Button(tr("Select all")) { act("All") }.keyboardShortcut("a")
                        Button(tr("Read the folder again")) { act("Reload") }.keyboardShortcut("r")
                    }
                    .opacity(0)
                    .accessibilityHidden(true)
                }
            }
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            IconButton(tr("Folder above"), systemImage: "arrow.up") { act("Up") }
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
            .help(tr("Open Folder…"))
            .keyboardShortcut("o")
            ImportFromPhotos()
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Menu {
                Picker(tr("Sort by"), selection: Binding(get: { lib["order"]["sort"].string ?? "Name" }, set: { act(["Sort": $0]) })) {
                    ForEach(engine.c["librarySorts"].array, id: \.self["key"].key) { k in Text(k["name"].string ?? "").tag(k["key"].key) }
                }
                Toggle(tr("Descending"), isOn: Binding(get: { lib["order"]["descending"].bool }, set: { act(["Descending": $0]) }))
                Divider()
                Button(tr("Read the folder again"), systemImage: "arrow.clockwise") { act("Reload") }
            } label: {
                Label(tr("Sort by"), systemImage: "arrow.up.arrow.down")
            }
            .help(tr("Sort by"))
            Menu {
                Button(tr("Select all"), systemImage: "checkmark.circle") { act("All") }
                Button(tr("Select none"), systemImage: "circle") { act("Clear") }
                    .disabled((lib["selected"].int ?? 0) == 0)
            } label: {
                Label(tr("Select"), systemImage: "checklist")
            }
            .help(tr("Select"))
        }
        // Photos' zoom: smaller or larger tiles.
        ToolbarItem(placement: .primaryAction) {
            ControlGroup {
                IconButton(tr("Smaller"), systemImage: "minus.magnifyingglass") { resize(-1) }
                    .disabled(tile <= Self.sizes.first!)
                    .keyboardShortcut("-")
                IconButton(tr("Larger"), systemImage: "plus.magnifyingglass") { resize(1) }
                    .disabled(tile >= Self.sizes.last!)
                    .keyboardShortcut("+")
            }
        }
        #if os(iOS)
        ToolbarItem(placement: .primaryAction) {
            Button(tr("Preferences"), systemImage: "gearshape") { engine.showPrefs = true }
        }
        #endif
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
            VStack(spacing: 12) {
                Button(tr("Open Folder…"), systemImage: "folder") { engine.cmd("libraryChoose") }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                if let last = lib["last"]["label"].string {
                    Button(last, systemImage: "clock.arrow.circlepath") { act(["Open": lib["last"]["path"].string ?? ""]) }
                }
                if let session = lib["session"].string {
                    Button(session, systemImage: "photo.on.rectangle") { engine.cmd("librarySession") }
                }
                ImportFromPhotos(prominent: true)
            }
            .buttonStyle(.bordered)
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
    @State private var geometry = GridGeometry()
    /// Where the arrow keys are, among the folders then the photos; its ring shows once they are used.
    @State private var cursor: Int?
    @State private var ring = false
    @FocusState private var focused: Bool
    #if os(macOS)
    /// The rectangle dragged over the grid, in its content: where it began, where it is.
    @State private var band: (from: CGPoint, to: CGPoint)?
    /// The pointer, in the part in sight.
    @State private var pointer = CGPoint.zero
    @State private var banded: [Int]?
    @GestureState private var dragging = false
    #endif

    private var folders: [JSON] { engine.library["folders"].array }

    var body: some View {
        let lib = engine.library
        let picked = Set(lib["picked"].array.compactMap(\.int))
        let folders = folders
        let photos = engine.libraryPhotos
        let kinds = engine.c["libraryKinds"].array
        let kind = kinds.firstIndex { $0["key"] == lib["order"]["kind"] } ?? 0
        ScrollViewReader { proxy in
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: tile), spacing: GridGeometry.gap.width)], spacing: GridGeometry.gap.height) {
                    // By path: the photos' places (0, 1, …) are their ids, for scrolling to them.
                    ForEach(Array(folders.enumerated()), id: \.element["path"].key) { n, f in
                        FolderTile(name: f["name"].string ?? "", path: f["path"].string ?? "", current: ring && cursor == n) {
                            act(["Open": f["path"].string ?? ""])
                        }
                        .id(f["path"].key)
                    }
                    ForEach(Array(photos.enumerated()), id: \.element["id"].key) { i, p in
                        let place = folders.count + i
                        PhotoTile(
                            id: p["id"].key, name: p["name"].string ?? "", format: p["format"].string ?? "", rating: p["rating"].int ?? 0,
                            picked: picked.contains(i), current: ring && cursor == place,
                            open: { act(["Preview": i]) },
                            toggle: { range in
                                clicked(place)
                                act(range ? ["Range": i] : ["Toggle": i])
                            },
                            rate: { n in engine.cmd("libraryRate", ["at": i, "n": n, "toggle": true]) },
                            rested: { act(["Hover": i]) }
                        )
                        .id(i)
                        .onAppear { inSight.insert(i); sendSeen() }
                        .onDisappear { inSight.remove(i); sendSeen() }
                        #if os(macOS)
                        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named("grid")) } action: { geometry.photo = (place, $0) }
                        #endif
                    }
                }
                .coordinateSpace(.named("grid"))
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .named("sight")) } action: { frame in
                    geometry.grid = frame
                    #if os(macOS)
                    if band != nil { stretch() }
                    #endif
                }
                #if os(macOS)
                .overlay(alignment: .topLeading) {
                    if let box = bandBox {
                        Rectangle().fill(Color.accentColor.opacity(0.2))
                            .overlay { Rectangle().strokeBorder(Color.accentColor) }
                            .frame(width: box.width, height: box.height)
                            .offset(x: box.minX, y: box.minY)
                            .allowsHitTesting(false)
                    }
                }
                #endif
                .padding(.horizontal, 20)
                .padding(.vertical, 12)
            }
            #if os(macOS)
            // Beside the tiles' own clicks, which a drag is not.
            .simultaneousGesture(
                DragGesture(minimumDistance: 6, coordinateSpace: .named("sight"))
                    .updating($dragging) { _, on, _ in on = true }
                    .onChanged { v in
                        pointer = v.location
                        if band == nil {
                            let from = geometry.content(v.startLocation)
                            band = (from, from)
                        }
                        stretch()
                    }
            )
            // Not `onEnded`, which a cancelled drag never calls.
            .onChange(of: dragging) { if !dragging { endBand() } }
            .onDisappear(perform: endBand)
            .task(id: dragging) {
                while dragging, !Task.isCancelled {
                    scrollAtEdge(proxy)
                    try? await Task.sleep(for: .milliseconds(150))
                }
            }
            #endif
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { geometry.height = $0 }
            .coordinateSpace(.named("sight"))
            .overlay {
                if lib["loading"].bool && photos.isEmpty {
                    ProgressView().controlSize(.large)
                } else if photos.isEmpty && folders.isEmpty {
                    if lib["error"].isNull && kind > 0 {
                        ContentUnavailableView {
                            Label(tr("No photos of this kind here"), systemImage: "photo.on.rectangle.angled")
                        } actions: {
                            Button(tr("All photos")) { act(["Kind": kinds[0]["key"].key]) }
                        }
                    } else {
                        ContentUnavailableView(
                            lib["error"].isNull ? tr("No photos here") : tr("Cannot read this folder"),
                            systemImage: "photo.on.rectangle.angled",
                            description: Text(lib["error"].string ?? "")
                        )
                    }
                }
            }
            .safeAreaBar(edge: .top) {
                // Where there is something to filter, or to show again.
                if !photos.isEmpty || kind > 0 {
                    Segments(names: kinds.map { $0["name"].string ?? "" }, index: kind) { act(["Kind": kinds[$0]["key"].key]) }
                        .accessibilityLabel(tr("Show"))
                        .frame(maxWidth: 420)
                        .padding(.horizontal, 20)
                        .padding(.vertical, 8)
                        .frame(maxWidth: .infinity)
                }
            }
            .focusable()
            .focusEffectDisabled()
            .focused($focused)
            .onAppear { focused = true }
            .onKeyPress(phases: [.down, .repeat]) { keys($0, proxy) }
            // Sorted, filtered or read again, the keys stay on their tile, or on none if it is gone.
            .onChange(of: [folders, photos]) { old, new in
                func keys(_ tiles: [[JSON]]) -> [String] { tiles[0].map { $0["path"].key } + tiles[1].map { $0["id"].key } }
                guard let was = cursor.flatMap({ keys(old)[safe: $0] }) else { return }
                cursor = keys(new).firstIndex(of: was)
            }
            // The photo last seen large, or in the editor; the grid may come after it was asked for.
            .onChange(of: lib["reveal"][1].int, initial: true) {
                guard (lib["reveal"][1].int ?? 0) > 0, let at = lib["reveal"][0].int else { return }
                cursor = folders.count + at
                withAnimation(.smooth) { proxy.scrollTo(at, anchor: .center) }
            }
        }
    }

    /// The keys go on from the tile clicked, without their ring.
    private func clicked(_ place: Int) { (cursor, ring, focused) = (place, false, true) }

    private func keys(_ key: KeyPress, _ proxy: ScrollViewProxy) -> KeyPress.Result {
        let count = folders.count + engine.libraryPhotos.count
        guard key.modifiers.isDisjoint(with: [.command, .option, .control]), count > 0 else { return .ignored }
        let cols = geometry.columns(tile)
        let at = cursor.map { min($0, count - 1) }
        let photo = at.flatMap { $0 >= folders.count ? $0 - folders.count : nil }
        let by: Int
        switch key.key {
        case .leftArrow: by = -1
        case .rightArrow: by = 1
        case .upArrow: by = -cols
        case .downArrow: by = cols
        case .return:
            guard let at else { return .ignored }
            act(photo.map { ["Preview": $0] } ?? ["Open": folders[at]["path"].string ?? ""])
            return .handled
        case .space:
            guard let photo else { return .ignored }
            act(["Toggle": photo])
            return .handled
        default:
            guard let photo, let n = Int(key.characters), (0...5).contains(n) else { return .ignored }
            engine.cmd("libraryRate", ["at": photo, "n": n, "toggle": false])
            return .handled
        }
        var to = at.map { $0 + by } ?? 0
        // Down from the last full row: the last photo, in the row under it.
        if to >= count, let at, to / cols > at / cols, (count - 1) / cols > at / cols { to = count - 1 }
        if (0..<count).contains(to) { cursor = to }
        ring = true
        if let cursor { scroll(proxy, to: cursor) }
        return .handled
    }

    /// Just enough for the tile at `place` to be in sight.
    private func scroll(_ proxy: ScrollViewProxy, to place: Int) {
        if place < folders.count { proxy.scrollTo(folders[place]["path"].key) } else { proxy.scrollTo(place - folders.count) }
    }

    /// What is in sight, a few rows more on either side; sent only when it changes.
    private func sendSeen() {
        guard let lo = inSight.min(), let hi = inSight.max() else { return }
        let range = (max(0, lo - 12), hi + 12)
        guard range != seenSent else { return }
        seenSent = range
        engine.cmd("librarySeen", ["from": range.0, "to": range.1])
    }

    #if os(macOS)
    private var bandBox: CGRect? {
        band.map { CGRect(x: min($0.from.x, $0.to.x), y: min($0.from.y, $0.to.y), width: abs($0.from.x - $0.to.x), height: abs($0.from.y - $0.to.y)) }
    }

    /// The rectangle to the pointer, moved or scrolled under, and the photos in it; sent only when they change.
    private func stretch() {
        band?.to = geometry.content(pointer)
        guard let box = bandBox else { return }
        let (before, photos) = (folders.count, engine.libraryPhotos.indices)
        let inside = geometry.places(in: box, tile).map { $0 - before }.filter(photos.contains)
        guard inside != banded else { return }
        banded = inside
        act(["Band": inside])
    }

    private func endBand() {
        guard band != nil else { return }
        (band, banded) = (nil, nil)
        act(["Band": NSNull()])
    }

    /// The pointer near the top or the bottom while dragging: on to the next row there.
    private func scrollAtEdge(_ proxy: ScrollViewProxy) {
        let up = pointer.y < 40
        guard band != nil, up || pointer.y > geometry.height - 40 else { return }
        let edge = geometry.content(CGPoint(x: 0, y: up ? 0 : geometry.height)).y
        let past = GridGeometry.gap.height + 1
        guard let row = geometry.row(at: edge + (up ? -past : past), tile) else { return }
        let last = folders.count + engine.libraryPhotos.count - 1
        withAnimation(.linear(duration: 0.15)) { scroll(proxy, to: max(0, min(last, row * geometry.columns(tile)))) }
    }
    #endif
}

/// Where the grid's tiles are. Not observed: read by the keys and the pointer, while scrolling changes it all the time.
private final class GridGeometry {
    /// Between columns, and between rows.
    static let gap = CGSize(width: 16, height: 20)
    /// The grid in the part in sight: its origin says how far it is scrolled.
    var grid = CGRect.zero
    /// The height of the part in sight.
    var height: CGFloat = 0
    /// A photo's place among folders and photos, and its frame in the grid. All photos are as large, so one tells where
    /// every other is, those not laid out included.
    var photo: (place: Int, frame: CGRect)?

    /// As many as `GridItem(.adaptive)` makes.
    func columns(_ tile: Double) -> Int { adaptiveColumns(grid.width, minimum: tile, gap: Self.gap.width) }

    /// A point in sight, in the grid.
    func content(_ p: CGPoint) -> CGPoint { CGPoint(x: p.x - grid.minX, y: p.y - grid.minY) }

    func row(at y: CGFloat, _ tile: Double) -> Int? {
        photo.map { $0.place / columns(tile) + Int(((y - $0.frame.minY) / ($0.frame.height + Self.gap.height)).rounded(.down)) }
    }

    /// The places whose tiles `box` touches.
    func places(in box: CGRect, _ tile: Double) -> [Int] {
        guard let photo, let top = row(at: box.minY, tile), let bottom = row(at: box.maxY, tile), bottom >= 0 else { return [] }
        let cols = columns(tile)
        let (w, h) = (photo.frame.width + Self.gap.width, photo.frame.height + Self.gap.height)
        return (max(0, top)...bottom).flatMap { r in
            (0..<cols).filter { c in
                photo.frame.offsetBy(dx: CGFloat(c - photo.place % cols) * w, dy: CGFloat(r - photo.place / cols) * h).intersects(box)
            }
            .map { r * cols + $0 }
        }
    }
}

/// Around the tile the arrow keys are on.
private struct CursorRing: ViewModifier {
    let on: Bool
    func body(content: Content) -> some View {
        content.overlay { if on { RoundedRectangle(cornerRadius: Tile.radius + 4).strokeBorder(.primary.opacity(0.7), lineWidth: 2).padding(-5) } }
    }
}

private struct FolderTile: View {
    let name: String
    let path: String
    let current: Bool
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
        .modifier(CursorRing(on: current))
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
    let format: String
    let rating: Int
    let picked: Bool
    /// The arrow keys are on it.
    let current: Bool
    let open: () -> Void
    let toggle: (_ range: Bool) -> Void
    let rate: (Int) -> Void
    /// The pointer stayed on it: its large copy is read ahead of the click.
    let rested: () -> Void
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
                // RAWs in the accent colour, the others muted: told apart at a glance.
                .overlay(alignment: .topLeading) {
                    if !format.isEmpty {
                        Text(format).font(.caption2.weight(.bold)).foregroundStyle(.white)
                            .padding(.horizontal, 6).padding(.vertical, 2)
                            .background(format == "RAW" ? Color.accentColor : .black.opacity(0.6), in: .rect(cornerRadius: 5))
                            .padding(8)
                    }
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
        .modifier(CursorRing(on: current))
        .onHover { hover = $0 }
        .task(id: hover) {
            guard hover, (try? await Task.sleep(for: .milliseconds(150))) != nil else { return }
            rested()
        }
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
        .accessibilityLabel("\(name), \(format)" + (picked ? ", " + tr("Selected") : ""))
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
                        IconButton(tr("Previous photo"), systemImage: "chevron.left") { act(["Step": -1]) }
                            .disabled(at == 0)
                            .keyboardShortcut(.leftArrow, modifiers: [])
                        Text("\(large["name"].string ?? "")   \(at + 1) / \(count)")
                            .font(.callout.monospacedDigit()).lineLimit(1)
                        IconButton(tr("Next photo"), systemImage: "chevron.right") { act(["Step": 1]) }
                            .disabled(at + 1 >= count)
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
        // The label's closure is Sendable: it gets values, not the view's state.
        let (title, busy) = (tr("Import from Photos"), importing)
        PhotosPicker(selection: $items, matching: .images, preferredItemEncoding: .current) {
            Label(title, systemImage: busy ? "arrow.down.circle" : "photo.on.rectangle.angled")
                .symbolEffect(.pulse, isActive: busy)
        }
        .controlSize(prominent ? .large : .regular)
        .onChange(of: items) {
            guard !items.isEmpty else { return }
            let picked = items
            items = []
            importing = true
            Task {
                let dir = Access.ownFolder("Imported")
                var failed = 0
                for item in picked where (try? await item.loadTransferable(type: PickedFile.self)) == nil { failed += 1 }
                importing = false
                if failed > 0 { engine.toast(tr("Photos that could not be imported: {}", String(failed))) }
                guard failed < picked.count else { return }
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
        let dest = Access.freeURL(in: Access.ownFolder("Imported"), name: file.lastPathComponent)
        try FileManager.default.copyItem(at: file, to: dest)
        return dest
    }
}
#endif
