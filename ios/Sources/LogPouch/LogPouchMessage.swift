public enum LogPrivacy { case `public`, `private`, sensitive }

public struct LogPouchMessage: ExpressibleByStringInterpolation, ExpressibleByStringLiteral {
    let text: String                       // assembled human-readable message (raw; core redacts)
    let fields: [String: LogValue]         // structured capture of interpolated values

    public init(stringLiteral value: String) { text = value; fields = [:] }
    public init(stringInterpolation: StringInterpolation) {
        text = stringInterpolation.text
        fields = stringInterpolation.fields
    }

    public struct StringInterpolation: StringInterpolationProtocol {
        var text = ""
        var fields: [String: LogValue] = [:]
        private var counter = 0

        public init(literalCapacity: Int, interpolationCount: Int) {
            text.reserveCapacity(literalCapacity)
        }
        public mutating func appendLiteral(_ literal: String) { text += literal }

        public mutating func appendInterpolation(_ value: String, privacy: LogPrivacy = .public) {
            append(stringValue: value, logValue: logValue(for: value, privacy: privacy), privacy: privacy)
        }
        public mutating func appendInterpolation(_ value: Int, privacy: LogPrivacy = .public) {
            let s = String(value)
            append(stringValue: s, logValue: privacy == .public ? .public(Int64(value)) : .private(s), privacy: privacy)
        }
        public mutating func appendInterpolation<T: CustomStringConvertible>(_ value: T, privacy: LogPrivacy = .public) {
            let s = value.description
            append(stringValue: s, logValue: logValue(for: s, privacy: privacy), privacy: privacy)
        }

        private func logValue(for s: String, privacy: LogPrivacy) -> LogValue {
            switch privacy { case .public: return .public(s); case .private: return .private(s); case .sensitive: return .secret(s) }
        }
        private mutating func append(stringValue: String, logValue: LogValue, privacy: LogPrivacy) {
            // Put the RAW value into the text; the Rust core redacts it (value tags + regex).
            text += stringValue
            fields["arg\(counter)"] = logValue
            counter += 1
        }
    }
}
