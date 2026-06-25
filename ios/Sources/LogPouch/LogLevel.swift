public enum LogLevel: Equatable {
    case trace, debug, info, notice, warning, error, critical, fault

    func toFfi() -> FfiLevel {
        switch self {
        case .trace: return .trace
        case .debug: return .debug
        case .info: return .info
        case .notice: return .notice
        case .warning: return .warning
        case .error: return .error
        case .critical: return .critical
        case .fault: return .fault
        }
    }

    init(ffi: FfiLevel) {
        switch ffi {
        case .trace: self = .trace
        case .debug: self = .debug
        case .info: self = .info
        case .notice: self = .notice
        case .warning: self = .warning
        case .error: self = .error
        case .critical: self = .critical
        case .fault: self = .fault
        }
    }
}
