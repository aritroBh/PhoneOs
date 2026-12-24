import Testing
@testable import JarvisKit

@Suite("The screen gallery's signals")
struct GallerySignalTests {
    @Test("every signal has a name of its own and is found by it; each is asked or answered, never both")
    func names() {
        #expect(Set(GallerySignal.allCases.map(\.name)).count == GallerySignal.allCases.count)
        for signal in GallerySignal.allCases { #expect(GallerySignal(name: signal.name) == signal) }
        #expect(GallerySignal(name: "dev.jarvis.gallery.look") == nil)
        #expect(Set(GallerySignal.requests).union(GallerySignal.answers) == Set(GallerySignal.allCases))
        #expect(Set(GallerySignal.requests).isDisjoint(with: GallerySignal.answers))
    }
}
