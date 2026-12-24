import Foundation
import JarvisCore

/// The words of a heard request while they wait for the owner's Start, as the owner leaves
/// them.
public struct TranscriptDraft: Sendable, Equatable {
    public var text = ""
    /// The longest request the core takes; a longer one is refused, never cut.
    public let maxLength: Int
    private var shown: VoiceService.Transcript?

    public init(maxLength: Int = Int(clamping: voiceTimings().maxRequestChars)) {
        self.maxLength = maxLength
    }

    /// Takes over what was heard. The same transcript once more changes nothing: the row only
    /// came back to the screen, and the owner may have corrected the words before.
    public mutating func show(_ transcript: VoiceService.Transcript) {
        guard transcript != shown else { return }
        shown = transcript
        text = transcript.text
    }

    /// Counted as the core counts, in Unicode scalars: an emoji can be several.
    public var length: Int { text.unicodeScalars.count }
    public var isTooLong: Bool { length > maxLength }
    public var canStart: Bool { !isTooLong && !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
}
