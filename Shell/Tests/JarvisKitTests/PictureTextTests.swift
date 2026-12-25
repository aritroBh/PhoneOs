import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

// A control that the tree does not name, looked for in the text of a picture (`MissingControl`).

@Suite("A control that is not in the tree")
struct PictureTextTests {
    private let here = Rect(x: 20, y: 700, width: 120, height: 24)

    private func line(_ text: String, confidence: Double = 0.9, at frame: Rect? = nil) -> PictureText {
        PictureText(text: text, frame: frame ?? here, confidence: confidence)
    }

    @Test("its name in the picture says where it is", arguments: ["Continue", "CONTINUE", " Continue ›", "Continué…"])
    func seen(_ text: String) {
        #expect(MissingControl("Continue", in: [line("Welcome"), line(text)]) == .seen(here))
    }

    @Test("a longer line, another word or a guess of the reader is not it", arguments: [
        "Continue with Google", "Discontinue", "Cont inue", "",
    ])
    func others(_ text: String) {
        #expect(MissingControl("Continue", in: [line(text)]) == .notThere)
        #expect(MissingControl("Continue", in: [line("Continue", confidence: 0.3)]) == .notThere)
    }

    @Test("two of the same name: nobody knows which")
    func twice() {
        let there = Rect(x: 20, y: 100, width: 60, height: 24)
        #expect(MissingControl("Add", in: [line("Add"), line("Add", at: there)]) == .severalTimes)
    }

    @Test("other scripts, and a name without a word in it")
    func scripts() {
        #expect(MissingControl("发送", in: [line("发送")]) == .seen(here))
        #expect(MissingControl("…", in: [line("…"), line("")]) == .notThere)
    }

    @Test("a runner that cannot read pictures says so")
    func cannot() async throws {
        #expect(try await FakePhone().textInPicture() == nil)
    }
}
