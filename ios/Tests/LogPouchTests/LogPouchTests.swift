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
