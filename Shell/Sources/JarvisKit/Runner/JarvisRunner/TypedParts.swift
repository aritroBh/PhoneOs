/// How a text goes to XCTest's `typeText`.
///
/// On some iPhones with iOS 27 the characters after the first can vanish when an empty field gets
/// its text in one call, and the call still reports success: 1 and 2 of 10 texts arrived whole,
/// and 40 of 40 when the first character went in a call of its own
/// (docs/research/iphone/xcuitest-speed.md, rule 19). Every call hides the keyboard for about a
/// second on iOS 27, so a text that goes on where the last one ended is not split again.
public enum TypedParts {
    /// `text` in the parts that are sent one after the other. `goesOn`: the event before typed a
    /// text too, so the field is not empty.
    public static func of(_ text: String, goesOn: Bool) -> [String] {
        guard !goesOn, let first = text.first, text.count > 1 else { return [text] }
        return [String(first), String(text.dropFirst())]
    }
}
