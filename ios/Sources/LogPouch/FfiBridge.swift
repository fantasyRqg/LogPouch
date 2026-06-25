import Foundation

// The generated bindings expose module-scope free functions (`configure`, `flush`,
// `status`, `setMinimumLevel`, `deleteAllLogs`, `shutdown`, ...). The public `LogPouch`
// facade defines static methods with the SAME names, so calling them unqualified from
// inside the facade would be ambiguous (or recurse). These thin shims wrap each generated
// free function under a distinct `ffi*` name so the facade can call them unambiguously.
enum FfiBridge {
    static func ffiConfigure(config: FfiConfig, console: ConsoleSink?) throws {
        try configure(config: config, console: console)
    }

    static func ffiLogEvent(_ event: FfiLogEvent) {
        logEvent(event: event)
    }

    static func ffiFlush() throws {
        try flush()
    }

    static func ffiStatus() -> FfiStatus {
        status()
    }

    static func ffiSetMinimumLevel(_ level: FfiLevel) {
        setMinimumLevel(level: level)
    }

    static func ffiDeleteAllLogs() throws {
        try deleteAllLogs()
    }

    static func ffiCreateSupportBundle(outDir: String, options: FfiBundleOptions, metadata: FfiBundleMetadata) throws -> String {
        try createSupportBundle(outDir: outDir, options: options, metadata: metadata)
    }

    static func ffiShutdown() throws {
        try shutdown()
    }
}
