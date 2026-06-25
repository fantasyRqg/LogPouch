public enum LogValue {
    case publicValue(FfiValue)
    case privateValue(FfiValue)
    case secretValue(FfiValue)

    public static func `public`(_ v: String) -> LogValue { .publicValue(.str(v: v)) }
    public static func `public`(_ v: Int) -> LogValue { .publicValue(.i64(v: Int64(v))) }
    public static func `public`(_ v: Double) -> LogValue { .publicValue(.f64(v: v)) }
    public static func `public`(_ v: Bool) -> LogValue { .publicValue(.bool(v: v)) }

    public static func `private`(_ v: String) -> LogValue { .privateValue(.str(v: v)) }
    public static func `private`(_ v: Int) -> LogValue { .privateValue(.i64(v: Int64(v))) }
    public static func `private`(_ v: Double) -> LogValue { .privateValue(.f64(v: v)) }
    public static func `private`(_ v: Bool) -> LogValue { .privateValue(.bool(v: v)) }

    public static func secret(_ v: String) -> LogValue { .secretValue(.str(v: v)) }
    public static func secret(_ v: Int) -> LogValue { .secretValue(.i64(v: Int64(v))) }
    public static func secret(_ v: Double) -> LogValue { .secretValue(.f64(v: v)) }
    public static func secret(_ v: Bool) -> LogValue { .secretValue(.bool(v: v)) }

    func toFfi() -> FfiLogValue {
        switch self {
        case .publicValue(let v): return .public(v: v)
        case .privateValue(let v): return .private(v: v)
        case .secretValue(let v): return .secret(v: v)
        }
    }
}
