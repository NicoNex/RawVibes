import Foundation
import UniformTypeIdentifiers

/// The files and folders the user chose: on iPadOS only reachable through a security-scoped URL, so each is
/// kept open for the app's life and bookmarked, to be reopened at the next start (the library's folder, the
/// photos of the last session). The Mac's app is not sandboxed: nothing to keep.
nonisolated enum Access {
    private static let key = "bookmarks"

    /// Starts reaching `urls` and remembers them for the next start.
    static func keep(_ urls: [URL]) {
        #if os(iOS)
        var all = UserDefaults.standard.dictionary(forKey: key) as? [String: Data] ?? [:]
        for url in urls where url.startAccessingSecurityScopedResource() {
            guard let data = try? url.bookmarkData() else { continue }
            // A folder reaches what is inside it: drop the bookmarks it covers.
            all = all.filter { !$0.key.hasPrefix(url.path + "/") }
            all[url.path] = data
        }
        UserDefaults.standard.set(all, forKey: key)
        #endif
    }

    /// Reopens what was kept: before the editor starts, as it reads the last folder at once.
    static func restore() {
        #if os(iOS)
        let all = UserDefaults.standard.dictionary(forKey: key) as? [String: Data] ?? [:]
        var live: [String: Data] = [:]
        var lost = 0
        for (path, data) in all {
            var stale = false
            guard let url = try? URL(resolvingBookmarkData: data, options: [], relativeTo: nil, bookmarkDataIsStale: &stale),
                  url.startAccessingSecurityScopedResource() else {
                // Kept: its drive may only be unplugged. Not photos without end: some were deleted since.
                let photo = UTType(filenameExtension: (path as NSString).pathExtension)?.conforms(to: .image) ?? false
                if photo { lost += 1 }
                if !photo || lost <= 200 { live[path] = data }
                continue
            }
            live[url.path] = stale ? (try? url.bookmarkData()) ?? data : data
        }
        UserDefaults.standard.set(live, forKey: key)
        #endif
    }

    /// `name` in `dir`, numbered if taken; or the file there already that holds `data`.
    static func freeURL(in dir: URL, name: String, holding data: Data? = nil) -> URL {
        let file = URL(filePath: name)
        let (stem, ext) = (file.deletingPathExtension().lastPathComponent, file.pathExtension)
        var free = dir.appending(path: name)
        var n = 1
        while FileManager.default.fileExists(atPath: free.path) {
            if let data, (try? Data(contentsOf: free)) == data { return free }
            n += 1
            free = dir.appending(path: ext.isEmpty ? "\(stem) \(n)" : "\(stem) \(n).\(ext)")
        }
        return free
    }

    /// The app's own folder for `name` (Documents/<name>): visible in the Files app on iPadOS.
    static func ownFolder(_ name: String) -> URL {
        let dir = URL.documentsDirectory.appending(path: name, directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }
}
