import Foundation

// What the phone test may write down (docs/PHONE-TEST.md). The report leaves the phone, so its
// contents are bounded here, by type: numbers, yes or no, words out of this source code, and
// version numbers. There is no way to put a `String` in, so no screen text, name or address can
// get into the record or the report by a mistake in a step.

/// A word of the phone test, written in this source code ("rate_limited").
public struct PhoneTestWord: Sendable, Hashable, ExpressibleByStringLiteral, CustomStringConvertible {
    public let text: String

    public init(stringLiteral value: StaticString) {
        text = value.description
    }

    /// A word read back from the record; `nil` when it does not look like one.
    init?(stored: String) {
        guard Self.fits(stored) else { return nil }
        text = stored
    }

    /// Small letters, digits and underscores, a letter first, at most 40 of them.
    static func fits(_ text: String) -> Bool {
        let bytes = Array(text.utf8)
        guard let first = bytes.first, bytes.count <= 40, isSmallLetter(first) else { return false }
        return bytes.allSatisfy { isSmallLetter($0) || isDigit($0) || $0 == UInt8(ascii: "_") }
    }

    public var description: String { text }
}

/// A version or model number the system gives ("27.1", "iPhone18,2", "24B5055e"), or the commit a
/// build was made from ("e7bf508+"). Anything of another form is not taken.
public struct PhoneTestVersion: Sendable, Hashable, CustomStringConvertible {
    public let text: String

    /// `nil` unless `text` is letters, digits, full stops, commas and plus signs, at most 16, with
    /// a digit.
    public init?(_ text: String) {
        let bytes = Array(text.utf8)
        guard (1...16).contains(bytes.count), bytes.contains(where: isDigit),
              bytes.allSatisfy({ isDigit($0) || isSmallLetter($0) || isCapital($0) || ".,+".utf8.contains($0) })
        else { return nil }
        self.text = text
    }

    public var description: String { text }
}

private func isDigit(_ byte: UInt8) -> Bool { (UInt8(ascii: "0")...UInt8(ascii: "9")).contains(byte) }
private func isSmallLetter(_ byte: UInt8) -> Bool { (UInt8(ascii: "a")...UInt8(ascii: "z")).contains(byte) }
private func isCapital(_ byte: UInt8) -> Bool { (UInt8(ascii: "A")...UInt8(ascii: "Z")).contains(byte) }

/// One measured thing.
public enum PhoneTestValue: Sendable, Equatable {
    case number(Double)
    /// The same thing measured several times, in order.
    case numbers([Double])
    case flag(Bool)
    case word(PhoneTestWord)
    case version(PhoneTestVersion)

    /// Three decimals are more than any measurement here is good for, and keep the report short.
    static func rounded(_ value: Double) -> Double { (value * 1_000).rounded() / 1_000 }
}

/// A named value of a step ("read_ms").
public struct PhoneTestReading: Sendable, Equatable {
    public let name: PhoneTestWord
    public let value: PhoneTestValue

    public init(_ name: PhoneTestWord, _ value: PhoneTestValue) {
        self.name = name
        self.value = value
    }

    /// A number. One that is not finite was not measured: it is written as the word `none`.
    public init(_ name: PhoneTestWord, _ value: Double) {
        self.init(name, value.isFinite ? .number(PhoneTestValue.rounded(value)) : .word("none"))
    }

    public init(_ name: PhoneTestWord, _ value: Int) {
        self.init(name, Double(value))
    }

    public init(_ name: PhoneTestWord, _ values: [Double]) {
        self.init(name, .numbers(values.filter(\.isFinite).map(PhoneTestValue.rounded)))
    }

    public init(_ name: PhoneTestWord, _ value: Bool) {
        self.init(name, .flag(value))
    }

    public init(_ name: PhoneTestWord, _ value: PhoneTestWord) {
        self.init(name, .word(value))
    }

    /// A version the system gave; the word `none` when it has not the form of one.
    public init(_ name: PhoneTestWord, version: String?) {
        self.init(name, version.flatMap(PhoneTestVersion.init).map { .version($0) } ?? .word("none"))
    }
}

extension PhoneTestValue: Codable {
    public init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let flag = try? container.decode(Bool.self) {
            self = .flag(flag)
        } else if let number = try? container.decode(Double.self) {
            self = .number(number)
        } else if let numbers = try? container.decode([Double].self) {
            self = .numbers(numbers)
        } else if let text = try? container.decode(String.self) {
            if let word = PhoneTestWord(stored: text) {
                self = .word(word)
            } else if let version = PhoneTestVersion(text) {
                self = .version(version)
            } else {
                throw DecodingError.dataCorruptedError(in: container, debugDescription: "not a value of the phone test")
            }
        } else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "not a value of the phone test")
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .number(let number): try container.encode(number)
        case .numbers(let numbers): try container.encode(numbers)
        case .flag(let flag): try container.encode(flag)
        case .word(let word): try container.encode(word.text)
        case .version(let version): try container.encode(version.text)
        }
    }
}

extension PhoneTestReading: Codable {
    private enum CodingKeys: String, CodingKey { case name, value }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let text = try container.decode(String.self, forKey: .name)
        guard let name = PhoneTestWord(stored: text) else {
            throw DecodingError.dataCorruptedError(forKey: .name, in: container, debugDescription: "not a name of the phone test")
        }
        self.name = name
        value = try container.decode(PhoneTestValue.self, forKey: .value)
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(name.text, forKey: .name)
        try container.encode(value, forKey: .value)
    }
}

extension Array where Element == PhoneTestReading {
    public subscript(name: PhoneTestWord) -> PhoneTestValue? {
        last { $0.name == name }?.value
    }

    public func number(_ name: PhoneTestWord) -> Double? {
        if case .number(let number)? = self[name] { return number }
        return nil
    }

    public func numbers(_ name: PhoneTestWord) -> [Double]? {
        if case .numbers(let numbers)? = self[name] { return numbers }
        return nil
    }

    public func flag(_ name: PhoneTestWord) -> Bool? {
        if case .flag(let flag)? = self[name] { return flag }
        return nil
    }

    public func word(_ name: PhoneTestWord) -> PhoneTestWord? {
        if case .word(let word)? = self[name] { return word }
        return nil
    }

    /// Takes `reading`; one of the same name is replaced where it stands.
    mutating func keep(_ reading: PhoneTestReading) {
        if let i = firstIndex(where: { $0.name == reading.name }) {
            self[i] = reading
        } else {
            append(reading)
        }
    }
}

/// The middle one of several measurements (the mean of the middle two for an even number).
func median(_ values: [Double]) -> Double? {
    guard !values.isEmpty else { return nil }
    let sorted = values.sorted()
    let half = sorted.count / 2
    return sorted.count % 2 == 1 ? sorted[half] : (sorted[half - 1] + sorted[half]) / 2
}
