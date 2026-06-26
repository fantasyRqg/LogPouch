import XCTest
@testable import LogPouch

final class LogPouchSmokeTests: XCTestCase {
    func testFfiStatusReachableBeforeConfigure() throws {
        // The generated binding exposes a top-level `status()` returning FfiStatus.
        // Before configure, the engine is not configured → enabled == false.
        let st = status()
        XCTAssertFalse(st.enabled)
    }
}

final class ValueTypeTests: XCTestCase {
    func testLevelBridges() {
        XCTAssertEqual(LogLevel.error.toFfi(), FfiLevel.error)
        XCTAssertEqual(LogLevel(ffi: .fault), .fault)
    }

    func testConfigDefaultsAndBridge() {
        let dir = NSTemporaryDirectory() + "lp_cfg"
        let cfg = LogPouchConfig.releaseDefault(directory: dir)
        XCTAssertEqual(cfg.minimumLevel, .info)
        XCTAssertEqual(cfg.maxFiles, 10)
        let ffi = cfg.toFfi()
        XCTAssertEqual(ffi.logDirectory, dir)
        XCTAssertEqual(ffi.maxFiles, 10)
        XCTAssertEqual(ffi.redaction, .mobileSafe)
    }

    func testLogValueTags() {
        XCTAssertEqual(LogValue.private("secret").toFfi(), FfiLogValue.private(v: .str(v: "secret")))
        XCTAssertEqual(LogValue.public(3).toFfi(), FfiLogValue.public(v: .i64(v: 3)))
        // Parity + float across public/private/secret tags.
        XCTAssertEqual(LogValue.public("s").toFfi(), FfiLogValue.public(v: .str(v: "s")))
        XCTAssertEqual(LogValue.public(true).toFfi(), FfiLogValue.public(v: .bool(v: true)))
        XCTAssertEqual(LogValue.public(3.0).toFfi(), FfiLogValue.public(v: .f64(v: 3.0)))
        XCTAssertEqual(LogValue.secret("x").toFfi(), FfiLogValue.secret(v: .str(v: "x")))
        XCTAssertEqual(LogValue.private(7).toFfi(), FfiLogValue.private(v: .i64(v: 7)))
        XCTAssertEqual(LogValue.secret(2.5).toFfi(), FfiLogValue.secret(v: .f64(v: 2.5)))
    }
}

final class FacadeTests: XCTestCase {
    func tempDir(_ name: String) -> String {
        let d = NSTemporaryDirectory() + "lp_facade_\(name)_\(UUID().uuidString)"
        try? FileManager.default.createDirectory(atPath: d, withIntermediateDirectories: true)
        return d
    }

    func testConfigureLogFlushRedactDeleteShutdown() throws {
        let dir = tempDir("e2e")
        var cfg = LogPouchConfig.releaseDefault(directory: dir)
        cfg.minimumLevel = .trace
        LogPouch.configure(cfg)

        LogPouch.log(level: .info, tag: "Net", message: "contact user@example.com now", metadata: [:])
        let flushed = expectation(description: "flush")
        Task { try await LogPouch.flush(); flushed.fulfill() }
        wait(for: [flushed], timeout: 5)

        let active = dir + "/logpouch-active.jsonl"
        let contents = try String(contentsOfFile: active, encoding: .utf8)
        XCTAssertTrue(contents.contains("\"message\""), "wrote a JSONL line")
        XCTAssertFalse(contents.contains("user@example.com"), "email redacted across FFI")

        XCTAssertTrue(LogPouch.status().enabled)

        try LogPouch.deleteAllLogs()
        XCTAssertFalse(FileManager.default.fileExists(atPath: active), "logs deleted")

        LogPouch.shutdown()
    }
}

final class LoggerTests: XCTestCase {
    func tempDir(_ name: String) -> String {
        let d = NSTemporaryDirectory() + "lp_logger_\(name)_\(UUID().uuidString)"
        try? FileManager.default.createDirectory(atPath: d, withIntermediateDirectories: true)
        return d
    }

    func testCategoryLoggerWritesAndPrivacyInterpolationRedacts() throws {
        let dir = tempDir("logger")
        var cfg = LogPouchConfig.releaseDefault(directory: dir)
        cfg.minimumLevel = .trace
        cfg.redaction = .mobileSafe
        LogPouch.configure(cfg)

        let log = LogPouch.logger(category: "Checkout")
        let email = "buyer@example.com"
        log.info("user \(email, privacy: .private) checked out cart \(42, privacy: .public)")

        let flushed = expectation(description: "flush")
        Task { try await LogPouch.flush(); flushed.fulfill() }
        wait(for: [flushed], timeout: 5)

        let contents = try String(contentsOfFile: dir + "/logpouch-active.jsonl", encoding: .utf8)
        XCTAssertTrue(contents.contains("Checkout"), "category present")
        XCTAssertFalse(contents.contains("buyer@example.com"), "private interpolation redacted")
        XCTAssertTrue(contents.contains("42"), "public interpolation preserved")
        LogPouch.shutdown()
    }
}

final class SessionAndLevelTests: XCTestCase {
    func tempDir(_ name: String) -> String {
        let d = NSTemporaryDirectory() + "lp_session_\(name)_\(UUID().uuidString)"
        try? FileManager.default.createDirectory(atPath: d, withIntermediateDirectories: true)
        return d
    }

    func testLoggedEventCarriesNonEmptySessionId() throws {
        let dir = tempDir("sid")
        var cfg = LogPouchConfig.releaseDefault(directory: dir)
        cfg.minimumLevel = .trace
        LogPouch.configure(cfg)

        LogPouch.info("session probe")

        let flushed = expectation(description: "flush")
        Task { try await LogPouch.flush(); flushed.fulfill() }
        wait(for: [flushed], timeout: 5)

        let contents = try String(contentsOfFile: dir + "/logpouch-active.jsonl", encoding: .utf8)
        // End-to-end proof: the core stamps a real session id through iOS → FFI → core.
        XCTAssertFalse(contents.contains("\"session_id\":\"\""), "session_id must not be empty")
        XCTAssertTrue(contents.range(of: "\"session_id\":\"[^\"]+\"", options: .regularExpression) != nil,
                      "a non-empty session_id is present")
        LogPouch.shutdown()
    }

    func testGlobalLevelRouting() throws {
        let dir = tempDir("levels")
        var cfg = LogPouchConfig.releaseDefault(directory: dir)
        cfg.minimumLevel = .trace
        LogPouch.configure(cfg)

        LogPouch.warning("warn line")
        LogPouch.debug("debug line")

        let flushed = expectation(description: "flush")
        Task { try await LogPouch.flush(); flushed.fulfill() }
        wait(for: [flushed], timeout: 5)

        let contents = try String(contentsOfFile: dir + "/logpouch-active.jsonl", encoding: .utf8)
        XCTAssertTrue(contents.contains("warn line"))
        XCTAssertTrue(contents.contains("debug line"))
        XCTAssertTrue(contents.contains("\"warning\"") || contents.contains("\"level\":\"warning\""),
                      "warning level routed")
        LogPouch.shutdown()
    }
}

final class GlobalAndBundleTests: XCTestCase {
    func testGlobalCallsAndBundleCreation() throws {
        let dir = NSTemporaryDirectory() + "lp_bundle_\(UUID().uuidString)"
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        var cfg = LogPouchConfig.releaseDefault(directory: dir)
        cfg.minimumLevel = .trace
        LogPouch.configure(cfg)

        LogPouch.info("app started")
        LogPouch.error("load failed")

        let out = dir + "/out"
        let bundled = expectation(description: "bundle")
        var bundleURL: URL?
        Task {
            try await LogPouch.flush()
            bundleURL = try await LogPouch.createSupportBundle(outputDirectory: out)
            bundled.fulfill()
        }
        wait(for: [bundled], timeout: 10)

        let url = try XCTUnwrap(bundleURL)
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path), "bundle zip exists")
        XCTAssertTrue(url.path.hasSuffix(".zip"))
        LogPouch.shutdown()
    }
}

final class CustomPrefixTests: XCTestCase {
    func testConfigurableFileNamePrefix() throws {
        let dir = NSTemporaryDirectory() + "lp_prefix_\(UUID().uuidString)"
        try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        var cfg = LogPouchConfig.releaseDefault(directory: dir)
        cfg.minimumLevel = .trace
        cfg.fileNamePrefix = "acme-mobile"   // custom, hyphenated

        LogPouch.configure(cfg)
        LogPouch.info("started", tag: "App")
        let flushed = expectation(description: "flush")
        Task { try await LogPouch.flush(); flushed.fulfill() }
        wait(for: [flushed], timeout: 5)

        // Active file uses the configured prefix; no default-prefix file is created.
        XCTAssertTrue(FileManager.default.fileExists(atPath: dir + "/acme-mobile-active.jsonl"),
                      "active file should use the configured prefix")
        XCTAssertFalse(FileManager.default.fileExists(atPath: dir + "/logpouch-active.jsonl"),
                       "no default-prefix file should be created")
        LogPouch.shutdown()
    }
}
