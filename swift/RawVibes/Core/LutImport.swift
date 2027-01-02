import Compression
import Foundation

/// LUTs opened with RawVibes (the Finder, the Files app, another app's share sheet; Lumix Lab shares them zipped): each
/// `.cube`, `.vlt` or HALD `.png` into the LUT folder, the one chosen or else Documents/LUTs, which then becomes the LUT
/// folder (`LutImport.kt`).
enum LutImport {
    /// A LUT by its name; a PNG only when it says it is a HALD, as any photo is a PNG too.
    nonisolated static func isLut(_ name: String) -> Bool {
        let (name, ext) = (name.lowercased(), (name as NSString).pathExtension.lowercased())
        return ["cube", "vlt"].contains(ext) || (ext == "png" && name.contains(/(^|[^a-z])hald([^a-z]|$)/))
    }

    nonisolated private static func isZip(_ url: URL) -> Bool { url.pathExtension.lowercased() == "zip" }

    /// Whether `url` is something to import as LUTs rather than a photo to open.
    static func accepts(_ url: URL) -> Bool { isZip(url) || isLut(url.lastPathComponent) }

    /// Where LUTs go. Only an unset folder falls back to the app's own: one the user chose is never replaced.
    @discardableResult static func folder() -> URL {
        if let set = Engine.shared.s["lutFolder"].string, !set.isEmpty {
            let dir = URL(filePath: set)
            // Made again if it is gone: deleted in the Files app, say.
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            return dir
        }
        let dir = Access.ownFolder("LUTs")
        Engine.shared.cmd("lutFolder", ["path": dir.path])
        return dir
    }

    static func add(_ urls: [URL]) {
        let dir = folder()
        Task {
            let (added, failed) = await copy(urls, into: dir)
            if !added.isEmpty { Engine.shared.cmd("reload") }
            Engine.shared.toast(
                !failed.isEmpty ? tr("Could not add: {}", failed.joined(separator: ", "))
                    : added.isEmpty ? tr("No new LUTs in what was shared.")
                    : added.count == 1 ? tr("LUT added: {}", added[0]) : tr("{} LUTs added", String(added.count)))
        }
    }

    /// Off the main actor: a file in iCloud may have to come down first.
    @concurrent private static func copy(_ urls: [URL], into dir: URL) async -> (added: [String], failed: [String]) {
        var added: [String] = [], failed: [String] = []
        func save(_ name: String, _ data: Data) {
            do {
                if let out = try write(data, name, into: dir) { added.append(out) }
            } catch {
                failed.append(name)
            }
        }
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            guard let data = try? Data(contentsOf: url, options: .mappedIfSafe) else {
                failed.append(url.lastPathComponent)
                continue
            }
            guard isZip(url) else {
                save(url.lastPathComponent, data)
                continue
            }
            let whole = Zip.each(data, where: isLut) { name, data in
                if let data { save(name, data) } else { failed.append(name) }
            }
            if !whole { failed.append(url.lastPathComponent) }
        }
        return (added, failed)
    }

    /// `data` as `name` in `dir`, or beside one of that name; nil if it is there already, under its name or a numbered one.
    nonisolated private static func write(_ data: Data, _ name: String, into dir: URL) throws -> String? {
        let at = Access.freeURL(in: dir, name: name, holding: data)
        guard !FileManager.default.fileExists(atPath: at.path) else { return nil }
        try data.write(to: at, options: .atomic)
        return at.lastPathComponent
    }
}

/// Just enough of ZIP to read small files out of one, which Foundation cannot: stored and deflated entries, by the
/// central directory. shortcut: no ZIP64 and no encryption, which a handful of LUTs never needs.
nonisolated enum Zip {
    /// A LUT is a few MB at most: anything far larger is not one (or is a zip bomb).
    private static let most = 64 << 20

    /// Gives `body` the files whose own name `wanted` takes, one at a time, each with its contents (nil: damaged, or packed
    /// in a way not read here). Their folders are dropped, so nothing is ever written outside where the caller puts it.
    /// False: not a ZIP, or a damaged one. `b` is a whole file's data, its indices from 0.
    static func each(_ b: Data, where wanted: (String) -> Bool, _ body: (String, Data?) -> Void) -> Bool {
        func le(_ at: Int, _ n: Int) -> Int? {
            guard at >= 0, at + n <= b.count else { return nil }
            return (0..<n).reduce(0) { $0 | Int(b[at + $1]) << (8 * $1) }
        }
        // The end record: 22 bytes, then a comment of up to 64 KB.
        let first = max(0, b.count - 22 - 65535)
        guard b.count >= 22, let end = stride(from: b.count - 22, through: first, by: -1).first(where: { le($0, 4) == 0x0605_4b50 }),
              let count = le(end + 10, 2), var at = le(end + 16, 4) else { return false }
        for _ in 0..<count {
            guard le(at, 4) == 0x0201_4b50, let method = le(at + 10, 2), let packed = le(at + 20, 4), let size = le(at + 24, 4),
                  let nameLength = le(at + 28, 2), let extra = le(at + 30, 2), let comment = le(at + 32, 2), let local = le(at + 42, 4),
                  at + 46 + nameLength <= b.count else { return false }
            let path = String(decoding: b[at + 46..<at + 46 + nameLength], as: UTF8.self)
            at += 46 + nameLength + extra + comment
            let name = path.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? ""
            // A folder, a hidden file or the Mac's "__MACOSX" copies ("._name").
            guard !path.hasSuffix("/"), !name.isEmpty, !name.hasPrefix("."), wanted(name) else { continue }
            guard le(local, 4) == 0x0403_4b50, let n = le(local + 26, 2), let m = le(local + 28, 2),
                  size > 0, size <= most, local + 30 + n + m + packed <= b.count else {
                body(name, nil)
                continue
            }
            let start = local + 30 + n + m
            body(name, unpack(b[start..<start + packed], method, size))
        }
        return true
    }

    private static func unpack(_ packed: Data, _ method: Int, _ size: Int) -> Data? {
        if method == 0 { return packed.count == size ? Data(packed) : nil }
        guard method == 8, !packed.isEmpty else { return nil }
        // One byte more than it says: a file longer than that is damaged, not cut short in silence.
        var out = Data(count: size + 1)
        let n = out.withUnsafeMutableBytes { o in
            packed.withUnsafeBytes { i in
                compression_decode_buffer(o.bindMemory(to: UInt8.self).baseAddress!, size + 1, i.bindMemory(to: UInt8.self).baseAddress!, i.count, nil, COMPRESSION_ZLIB)
            }
        }
        return n == size ? out.prefix(size) : nil
    }
}
