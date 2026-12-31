import XCTest

/// Home with demo history, on an iPhone and on an iPad.
@MainActor
final class HomeUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")

    func testTheOpenNumbersLeaveTheDictationsInSight() {
        continueAfterFailure = false
        phone.launchArguments += ["-onboarded", "YES"]
        phone.launchEnvironment["HUSHPEN_TEST_HISTORY"] = "demo"
        phone.launch()
        let numbers = element("home.words")
        XCTAssertTrue(numbers.waitForExistence(timeout: 30))
        numbers.tap()
        let stats = element("home.stats")
        XCTAssertTrue(stats.waitForExistence(timeout: 5))
        sleep(1)
        // The open card is its row, the rings and the way to Stats. It once took the whole page of an iPad.
        XCTAssertLessThan(stats.frame.maxY - numbers.frame.minY, 420)
        XCTAssertTrue(element("home.latest").isHittable)
        numbers.tap()
    }

    private func element(_ id: String) -> XCUIElement {
        phone.descendants(matching: .any).matching(identifier: id).firstMatch
    }
}
