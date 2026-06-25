import Foundation

/// LogPouch — first-class local logging for iOS. Static facade over the Rust core (via UniFFI).
public enum LogPouch {
    private static let bgQueue = DispatchQueue(label: "io.logpouch.async", qos: .utility, attributes: .concurrent)
    private static var subsystem: String = Bundle.main.bundleIdentifier ?? "io.logpouch"

    /// Configure the logging engine. Non-crashing: the core rejects an unusable directory
    /// by throwing, which we swallow so initialization never crashes the host app (FR-THR-3).
    public static func configure(_ config: LogPouchConfig) {
        subsystem = Bundle.main.bundleIdentifier ?? "io.logpouch"
        let console: ConsoleSink? = config.mirrorToOSLog ? OSLogSink(subsystem: subsystem) : nil
        try? FfiBridge.ffiConfigure(config: config.toFfi(), console: console)
    }

    /// Enqueue a log event. Non-blocking; the core redacts and persists off the calling thread.
    public static func log(level: LogLevel, tag: String, message: String,
                           metadata: [String: LogValue] = [:], error: Error? = nil) {
        var ffiMeta: [String: FfiLogValue] = [:]
        for (k, v) in metadata { ffiMeta[k] = v.toFfi() }
        let errInfo: FfiErrorInfo? = error.map {
            FfiErrorInfo(kind: String(describing: type(of: $0)), message: String(describing: $0), stack: nil)
        }
        let event = FfiLogEvent(
            tsMillis: nowMillis(), level: level.toFfi(), tag: tag, message: message,
            thread: Thread.isMainThread ? "main" : nil, source: nil, error: errInfo,
            metadata: ffiMeta, sessionId: "")
        FfiBridge.ffiLogEvent(event)
    }

    public static func setMinimumLevel(_ level: LogLevel) {
        FfiBridge.ffiSetMinimumLevel(level.toFfi())
    }

    public static func status() -> LogPouchStatus {
        LogPouchStatus(ffi: FfiBridge.ffiStatus())
    }

    /// Flush pending logs to disk. Runs the blocking core call off-thread.
    public static func flush() async throws {
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            bgQueue.async {
                do { try FfiBridge.ffiFlush(); cont.resume() } catch { cont.resume(throwing: error) }
            }
        }
    }

    public static func deleteAllLogs() throws {
        try FfiBridge.ffiDeleteAllLogs()
    }

    /// Create a support bundle (archive of logs + metadata). Runs off-thread; returns the bundle path.
    public static func createSupportBundle(outputDirectory: String,
                                           includeDeviceInfo: Bool = true,
                                           includeSessionInfo: Bool = true,
                                           compress: Bool = true) async throws -> URL {
        let opts = FfiBundleOptions(includeDeviceInfo: includeDeviceInfo,
                                    includeSessionInfo: includeSessionInfo, compress: compress)
        let meta = FfiBundleMetadata(
            platform: "ios",
            logpouchVersion: "0.1.0",
            appBundleId: Bundle.main.bundleIdentifier ?? "io.logpouch",
            appVersion: (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0",
            appBuild: (Bundle.main.infoDictionary?["CFBundleVersion"] as? String) ?? "0")
        return try await withCheckedThrowingContinuation { (cont: CheckedContinuation<URL, Error>) in
            bgQueue.async {
                do {
                    let path = try FfiBridge.ffiCreateSupportBundle(outDir: outputDirectory, options: opts, metadata: meta)
                    cont.resume(returning: URL(fileURLWithPath: path))
                } catch { cont.resume(throwing: error) }
            }
        }
    }

    public static func shutdown() {
        try? FfiBridge.ffiShutdown()
    }

    static func nowMillis() -> UInt64 { UInt64(Date().timeIntervalSince1970 * 1000) }

    // MARK: - Global convenience calls (default tag "App")

    public static func debug(_ message: String, tag: String = "App")    { log(level: .debug, tag: tag, message: message) }
    public static func info(_ message: String, tag: String = "App")     { log(level: .info, tag: tag, message: message) }
    public static func notice(_ message: String, tag: String = "App")   { log(level: .notice, tag: tag, message: message) }
    public static func warning(_ message: String, tag: String = "App")  { log(level: .warning, tag: tag, message: message) }
    public static func error(_ message: String, tag: String = "App", error: Error? = nil) { log(level: .error, tag: tag, message: message, error: error) }
    public static func critical(_ message: String, tag: String = "App") { log(level: .critical, tag: tag, message: message) }
}
