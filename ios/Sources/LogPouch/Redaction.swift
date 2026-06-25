public enum Redaction: Equatable {
    case mobileSafe
    case none

    func toFfi() -> FfiRedaction {
        switch self {
        case .mobileSafe: return .mobileSafe
        case .none: return .none
        }
    }
}
