import Foundation

public struct LogPouchConfig {
    public var minimumLevel: LogLevel
    public var logDirectory: String
    public var maxFileSizeBytes: UInt64
    public var maxFiles: UInt32
    public var maxTotalSizeBytes: UInt64
    public var maxFileAgeSecs: UInt64
    public var compressionEnabled: Bool
    public var mirrorToOSLog: Bool
    public var flushIntervalMs: UInt64
    public var queueSize: UInt32
    public var journalSizeBytes: UInt32
    public var redaction: Redaction
    public var fileNamePrefix: String
    public var appVersion: String
    public var appBuild: String

    public init(minimumLevel: LogLevel, logDirectory: String,
                maxFileSizeBytes: UInt64 = 2 * 1024 * 1024, maxFiles: UInt32 = 10,
                maxTotalSizeBytes: UInt64 = 20 * 1024 * 1024, maxFileAgeSecs: UInt64 = 7 * 24 * 3600,
                compressionEnabled: Bool = true, mirrorToOSLog: Bool = false,
                flushIntervalMs: UInt64 = 1000, queueSize: UInt32 = 4096,
                journalSizeBytes: UInt32 = 512 * 1024, redaction: Redaction = .mobileSafe,
                fileNamePrefix: String = "logpouch",
                appVersion: String = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0",
                appBuild: String = (Bundle.main.infoDictionary?["CFBundleVersion"] as? String) ?? "0") {
        self.minimumLevel = minimumLevel
        self.logDirectory = logDirectory
        self.maxFileSizeBytes = maxFileSizeBytes
        self.maxFiles = maxFiles
        self.maxTotalSizeBytes = maxTotalSizeBytes
        self.maxFileAgeSecs = maxFileAgeSecs
        self.compressionEnabled = compressionEnabled
        self.mirrorToOSLog = mirrorToOSLog
        self.flushIntervalMs = flushIntervalMs
        self.queueSize = queueSize
        self.journalSizeBytes = journalSizeBytes
        self.redaction = redaction
        self.fileNamePrefix = fileNamePrefix
        self.appVersion = appVersion
        self.appBuild = appBuild
    }

    /// Default app-private log directory: Library/Application Support/LogPouch
    public static func defaultDirectory() -> String {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        let dir = (base ?? URL(fileURLWithPath: NSTemporaryDirectory())).appendingPathComponent("LogPouch")
        return dir.path
    }

    public static func releaseDefault(directory: String = LogPouchConfig.defaultDirectory()) -> LogPouchConfig {
        LogPouchConfig(minimumLevel: .info, logDirectory: directory, maxFiles: 10, mirrorToOSLog: false, redaction: .mobileSafe)
    }

    public static func debugDefault(directory: String = LogPouchConfig.defaultDirectory()) -> LogPouchConfig {
        LogPouchConfig(minimumLevel: .debug, logDirectory: directory, maxFiles: 5, mirrorToOSLog: true, redaction: .mobileSafe)
    }

    func toFfi() -> FfiConfig {
        FfiConfig(
            minimumLevel: minimumLevel.toFfi(), logDirectory: logDirectory, platform: "ios",
            appVersion: appVersion, appBuild: appBuild,
            fileNamePrefix: fileNamePrefix, fileExtension: "jsonl", format: .jsonl,
            maxFileSizeBytes: maxFileSizeBytes, maxFiles: maxFiles, maxTotalSizeBytes: maxTotalSizeBytes,
            maxFileAgeSecs: maxFileAgeSecs, compressionEnabled: compressionEnabled,
            mirrorToNativeConsole: mirrorToOSLog, flushIntervalMs: flushIntervalMs, queueSize: queueSize,
            overflowPolicy: .dropLowestLevel, journalSizeBytes: journalSizeBytes,
            sessionTrackingEnabled: true, crashMarkerEnabled: true, redaction: redaction.toFfi())
    }
}
