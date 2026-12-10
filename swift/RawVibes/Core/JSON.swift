import Foundation

/// A JSON document the editor publishes, read the way QML reads it: `s["develop"]["kelvin"].double`.
/// A missing key or index is `.null`, so lookups chain without optionals.
nonisolated enum JSON: Hashable, Sendable {
    case null
    case bool(Bool)
    case number(Double)
    case string(String)
    case array([JSON])
    case object([String: JSON])

    /// JSONSerialization, not JSONDecoder: the state comes with every slider tick, and this is several times faster.
    static func parse(_ text: String) -> JSON {
        guard let any = try? JSONSerialization.jsonObject(with: Data(text.utf8), options: .fragmentsAllowed) else { return .null }
        return JSON(any: any)
    }

    init(any: Any) {
        switch any {
        case let n as NSNumber:
            // NSNumber carries both: a CFBoolean is a bool, anything else a number.
            self = CFGetTypeID(n) == CFBooleanGetTypeID() ? .bool(n.boolValue) : .number(n.doubleValue)
        case let s as String: self = .string(s)
        case let a as [Any]: self = .array(a.map(JSON.init(any:)))
        case let o as [String: Any]: self = .object(o.mapValues(JSON.init(any:)))
        default: self = .null
        }
    }

    subscript(key: String) -> JSON {
        if case .object(let o) = self { o[key] ?? .null } else { .null }
    }

    subscript(index: Int) -> JSON {
        if case .array(let a) = self, a.indices.contains(index) { a[index] } else { .null }
    }

    var double: Double? { if case .number(let n) = self { n } else { nil } }
    var int: Int? { double.map { Int($0) } }
    var bool: Bool { if case .bool(let b) = self { b } else { false } }
    var string: String? { if case .string(let s) = self { s } else { nil } }
    var array: [JSON] { if case .array(let a) = self { a } else { [] } }
    var isNull: Bool { self == .null }
    var strings: [String] { array.compactMap(\.string) }
    var doubles: [Double] { array.compactMap(\.double) }
}

nonisolated extension JSON {
    /// An `id` the editor sends as a string or a number, as a string.
    var key: String {
        switch self {
        case .string(let s): s
        case .number(let n): String(Int(n))
        default: ""
        }
    }
}

nonisolated extension JSON {
    /// Back to what JSONSerialization writes, to send a value of the state in a command.
    var any: Any {
        switch self {
        case .null: NSNull()
        case .bool(let b): b
        case .number(let n): n
        case .string(let s): s
        case .array(let a): a.map(\.any)
        case .object(let o): o.mapValues(\.any)
        }
    }
}

nonisolated extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}
