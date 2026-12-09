import XCTest
import SwiftTreeSitter
import TreeSitterEgglog

final class TreeSitterEgglogTests: XCTestCase {
    func testCanLoadGrammar() throws {
        let parser = Parser()
        let language = Language(language: tree_sitter_egglog())
        XCTAssertNoThrow(try parser.setLanguage(language),
                         "Error loading Egglog grammar")
    }
}
