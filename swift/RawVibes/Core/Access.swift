import Foundation

/// The files and folders the user chose: on iPadOS only reachable through a security-scoped URL, so each is
/// kept open for the app's life and bookmarked, to be reopened at the next start (the library's folder, the
/// photos of the last session). On an unsandboxed Mac this changes nothing.
nonisolated enum Access {
    private static let key = "bookmarks"

    /// Starts reaching `url` and remembers it for the next start.
    static func keep(_ url: URL) {
        guard url.startAccessingSecurityScopedResource() else { return }
        guard let data = try? url.bookmarkData() else { return }
        var all = UserDefaults.standard.dictionary(forKey: key) as? [String: Data] ?? [:]
        // A folder reaches what is inside it: drop the bookmarks it covers.
        all = all.filter { !$0.key.hasPrefix(url.path + "/") }
        all[url.path] = data
        UserDefaults.standard.set(all, forKey: key)
    }

    /// Reopens what was kept: before the editor starts, as it reads the last folder at once.
    static func restore() {
        let all = UserDefaults.standard.dictionary(forKey: key) as? [String: Data] ?? [:]
        var live: [String: Data] = [:]
        for data in all.values {
            var stale = false
            guard let url = try? URL(resolvingBookmarkData: data, options: [], relativeTo: nil, bookmarkDataIsStale: &stale),
                  url.startAccessingSecurityScopedResource() else { continue }
            live[url.path] = stale ? (try? url.bookmarkData()) ?? data : data
        }
        UserDefaults.standard.set(live, forKey: key)
    }

    /// The app's own folder for `name` (Documents/<name>): visible in the Files app on iPadOS.
    static func ownFolder(_ name: String) -> URL {
        let dir = URL.documentsDirectory.appending(path: name, directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }
}
