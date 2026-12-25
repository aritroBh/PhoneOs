import Foundation
import JarvisCore

/// The version of iOS on a phone, in numbers.
public struct PhoneVersion: Sendable, Equatable {
    public var parts: [Int]

    /// Zeros at the end say nothing: 27 is 27.0.
    public init(_ parts: [Int]) {
        var parts = parts
        while parts.count > 1, parts.last == 0 { parts.removeLast() }
        self.parts = parts
    }

    public init(_ version: OperatingSystemVersion) {
        self.init([version.majorVersion, version.minorVersion, version.patchVersion])
    }

    /// Every version number that stands in `text` ("iOS 27.0.1." has one).
    static func all(in text: String) -> [PhoneVersion] {
        text.split { !($0.isASCII && $0.isNumber) && $0 != "." }.compactMap { word in
            let numbers = word.split(separator: ".").map { Int($0) }
            return numbers.isEmpty || numbers.contains(nil) ? nil : PhoneVersion(numbers.compactMap { $0 })
        }
    }

    /// As Settings writes it ("27.0").
    var words: SetupText {
        var text: SetupText = "\(parts.first ?? 0).\(parts.count > 1 ? parts[1] : 0)"
        for part in parts.dropFirst(2) { text = "\(text).\(part)" }
        return text
    }
}

/// In a file as Settings writes it.
extension PhoneVersion: Codable {
    public init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        let text = try container.decode(String.self)
        guard let version = Self.all(in: text).first, version.words.text == text else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "not a version of iOS")
        }
        self = version
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(words.text)
    }
}

/// The first real task: harmless on any phone (it opens a page of Settings and reads a line),
/// it shows the cursor move, and Jarvis knows the right answer, so it can say honestly whether
/// it worked.
public enum TryIt {
    public static let task = "Open Settings, go to General, then About, and tell me the iOS version. Change nothing."

    public enum Result: Sendable, Equatable {
        /// The answer holds this phone's version.
        case worked(PhoneVersion)
        /// Jarvis said it was done, and the answer is not this phone's version.
        case wrongAnswer(PhoneVersion)
        case stopped
        /// The phone stayed locked.
        case locked
        case failed

        public var isGood: Bool {
            if case .worked = self { return true }
            return false
        }

        public var title: SetupText {
            switch self {
            case .worked: "It works"
            case .wrongAnswer: "Not the right answer"
            case .stopped: "Stopped"
            case .locked: "The phone was locked"
            case .failed: "That did not work"
            }
        }

        /// In Jarvis's own words: the model's answer is not repeated here.
        public var sentence: SetupText {
            switch self {
            case .worked(let version): "Jarvis opened Settings and read the version of iOS: \(version.words)."
            case .wrongAnswer(let version): "Jarvis got to the end, but this iPhone has iOS \(version.words) and its answer says something else."
            case .stopped: "You stopped the task before its end."
            case .locked: "Jarvis cannot unlock the phone; unlock it and try again."
            case .failed: "Jarvis did not get to the end; a small model can lose its way, so try it once more."
            }
        }
    }

    public static func judge(_ outcome: Outcome, on phone: PhoneVersion) -> Result {
        switch outcome.status {
        case .success: PhoneVersion.all(in: outcome.summary).contains(phone) ? .worked(phone) : .wrongAnswer(phone)
        case .cancelled: .stopped
        case .interrupted: .locked
        case .failed, .blocked: .failed
        }
    }
}
