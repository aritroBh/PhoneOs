import Foundation
import JarvisCore

/// A line of text in a picture of the screen, read on the phone (`PhoneRunner.textInPicture`).
public struct PictureText: Sendable, Equatable {
    public var text: String
    /// In points of the screen, like the frames of the tree.
    public var frame: Rect
    /// How sure the reader is, from 0 to 1.
    public var confidence: Double

    public init(text: String, frame: Rect, confidence: Double) {
        self.text = text
        self.frame = frame
        self.confidence = confidence
    }
}

/// A control that was expected and that the tree does not name. Some apps draw their controls
/// without telling iOS about them, so before anybody says that it is not there, its name is
/// looked for once in the text of a picture (docs/research/iphone/xcuitest-speed.md, point 12).
///
/// This is the comparison alone. No runner reads pictures yet.
public enum MissingControl: Sendable, Equatable {
    /// The picture does not show it either.
    case notThere
    /// Here, once.
    case seen(Rect)
    /// More than once: nobody knows which one is meant.
    case severalTimes

    /// A reader less sure than this has guessed.
    static let sure = 0.5

    /// `name`: the control's label. A line has to be the name and nothing else: "Continue" is not
    /// "Continue with Google". Case, accents and what stands around the words (an arrow, dots)
    /// do not count.
    public init(_ name: String, in lines: [PictureText]) {
        let wanted = Self.words(name)
        let found = wanted.isEmpty ? [] : lines.filter { $0.confidence >= Self.sure && Self.words($0.text) == wanted }
        switch found.count {
        case 0: self = .notThere
        case 1: self = .seen(found[0].frame)
        default: self = .severalTimes
        }
    }

    private static func words(_ text: String) -> [String] {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
            .split { !$0.isLetter && !$0.isNumber }
            .map(String.init)
    }
}
