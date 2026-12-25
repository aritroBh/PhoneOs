import JarvisKit
import Testing

@Suite("How a text is sent to a field")
struct TypedPartsTests {
    @Test("The first character goes alone, whatever it is made of", arguments: [
        ("Running late", ["R", "unning late"]),
        ("ok", ["o", "k"]),
        // One character for the owner, seven for the encoding: never cut in two.
        ("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} home", ["\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", " home"]),
        ("e\u{301}t\u{e9}", ["e\u{301}", "t\u{e9}"]),
        ("5", ["5"]),
        ("", [""]),
    ])
    func firstAlone(text: String, parts: [String]) {
        #expect(TypedParts.of(text, goesOn: false) == parts)
        #expect(TypedParts.of(text, goesOn: false).joined() == text)
    }

    @Test("A text that goes on where the last one ended stays whole")
    func goesOn() {
        #expect(TypedParts.of("and the rest", goesOn: true) == ["and the rest"])
    }
}
