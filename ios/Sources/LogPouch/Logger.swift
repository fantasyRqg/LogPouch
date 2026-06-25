import Foundation

public struct Logger {
    private let category: String
    /// Drop-in source-compatible initializer mirroring `os.Logger(subsystem:category:)` (FR-MIG-2).
    /// Note: in v0.1 `subsystem` is advisory and not yet routed through the core — the effective
    /// OSLog subsystem is the app's bundle identifier. Only `category` is recorded (as the tag).
    public init(subsystem: String = Bundle.main.bundleIdentifier ?? "io.logpouch", category: String) {
        self.category = category
    }
    public init(category: String) { self.category = category }

    public func trace(_ m: LogPouchMessage)    { emit(.trace, m) }
    public func debug(_ m: LogPouchMessage)    { emit(.debug, m) }
    public func info(_ m: LogPouchMessage)     { emit(.info, m) }
    public func notice(_ m: LogPouchMessage)   { emit(.notice, m) }
    public func warning(_ m: LogPouchMessage)  { emit(.warning, m) }
    public func error(_ m: LogPouchMessage, error: Error? = nil)    { emit(.error, m, error) }
    public func critical(_ m: LogPouchMessage) { emit(.critical, m) }
    public func fault(_ m: LogPouchMessage)    { emit(.fault, m) }

    private func emit(_ level: LogLevel, _ m: LogPouchMessage, _ error: Error? = nil) {
        LogPouch.log(level: level, tag: category, message: m.text, metadata: m.fields, error: error)
    }
}

public extension LogPouch {
    static func logger(category: String) -> Logger { Logger(category: category) }
}
