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
    }
}
