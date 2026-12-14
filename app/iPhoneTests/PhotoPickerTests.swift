import Testing
import UIKit
@testable import OpenPile

@MainActor
struct PhotoPickerTests {
    /// It is asked for by name, so the compiler would not notice.
    @Test func theSystemStillHasIt() throws {
        let picker = try #require(PhotoPicker.controller { _ in })
        #expect(picker.responds(to: NSSelectorFromString("delegate")) && picker.value(forKey: "delegate") != nil)
    }
}
