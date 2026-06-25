import Foundation
import os

/// Bridges core console-mirror callbacks to os.Logger. Conforms to the generated ConsoleSink.
///
/// The message reaching this sink has already been redacted by the core, so `.public`
/// is correct here — we are not re-exposing raw PII.
///
/// `os.Logger` requires iOS 14+. The package deployment target is iOS 13, so the modern
/// Logger path is gated behind an availability check; older systems fall back to `os_log`.
final class OSLogSink: ConsoleSink {
    private let subsystem: String
    init(subsystem: String) { self.subsystem = subsystem }

    func write(level: FfiLevel, tag: String, message: String) {
        if #available(iOS 14.0, *) {
            let logger = os.Logger(subsystem: subsystem, category: tag)
            switch level {
            case .trace, .debug: logger.debug("\(message, privacy: .public)")
            case .info, .notice: logger.info("\(message, privacy: .public)")
            case .warning: logger.warning("\(message, privacy: .public)")
            case .error, .critical, .fault: logger.error("\(message, privacy: .public)")
            }
        } else {
            let log = OSLog(subsystem: subsystem, category: tag)
            let osType: OSLogType
            switch level {
            case .trace, .debug: osType = .debug
            case .info, .notice: osType = .info
            case .warning: osType = .default
            case .error, .critical, .fault: osType = .error
            }
            os_log("%{public}@", log: log, type: osType, message)
        }
    }
}
