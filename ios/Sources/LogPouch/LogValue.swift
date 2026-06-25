public enum LogValue {
    case publicValue(FfiValue)
    case privateValue(FfiValue)
    case secretValue(FfiValue)

    public static func `public`(_ v: String) -> LogValue { .publicValue(.str(v: v)) }
    public static func `public`(_ v: Int64) -> LogValue { .publicValue(.i64(v: v)) }
    public static func `public`(_ v: Bool) -> LogValue { .publicValue(.bool(v: v)) }
    public static func `private`(_ v: String) -> LogValue { .privateValue(.str(v: v)) }
    public static func secret(_ v: String) -> LogValue { .secretValue(.str(v: v)) }

    func toFfi() -> FfiLogValue {
        switch self {
        case .publicValue(let v): return .public(v: v)
        case .privateValue(let v): return .private(v: v)
        case .secretValue(let v): return .secret(v: v)
        }
    }
}
