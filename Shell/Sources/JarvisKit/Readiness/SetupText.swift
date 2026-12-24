import Foundation

/// The words of a check, an action or a notice of the setup. They are made of literals in this
/// source code, whole numbers and other `SetupText`s, and nothing else: there is no way to put
/// a `String` in. A label on the screen, a web page, a network answer or an error message can
/// therefore never become a line that tells the owner what to do.
public struct SetupText: Sendable, Hashable, ExpressibleByStringInterpolation, CustomStringConvertible {
    public let text: String

    public init(stringLiteral value: StaticString) {
        text = value.description
    }

    public init(stringInterpolation: StringInterpolation) {
        text = stringInterpolation.text
    }

    public var description: String { text }

    public struct StringInterpolation: StringInterpolationProtocol {
        fileprivate var text = ""

        public init(literalCapacity: Int, interpolationCount: Int) {
            text.reserveCapacity(literalCapacity + interpolationCount * 2)
        }

        public mutating func appendLiteral(_ literal: StaticString) {
            text += literal.description
        }

        public mutating func appendInterpolation(_ number: Int) {
            text += String(number)
        }

        public mutating func appendInterpolation(_ other: SetupText) {
            text += other.text
        }

        /// A size in gigabytes with one decimal ("2.4 GB"), as the phone's storage page counts
        /// them (1 GB = 1,000,000,000 bytes). Something that is needed is rounded `up` and
        /// something that is there down, so a sentence never says that 3.3 GB are not enough
        /// for 3.3 GB.
        public mutating func appendInterpolation(gigabytes bytes: Int64, up: Bool = false) {
            // In tenths, with whole numbers only: no locale, no rounding surprises.
            let tenths = max(0, bytes) / 100_000_000 + (up && max(0, bytes) % 100_000_000 > 0 ? 1 : 0)
            text += tenths % 10 == 0 ? "\(tenths / 10) GB" : "\(tenths / 10).\(tenths % 10) GB"
        }

        /// A share as whole percent ("42 %"). Never 100 before it is done.
        public mutating func appendInterpolation(percent share: Double) {
            let bounded = share.isFinite ? min(max(share, 0), 1) : 0
            text += bounded >= 1 ? "100 %" : "\(min(99, Int(bounded * 100))) %"
        }

        /// A time of day ("18:05").
        public mutating func appendInterpolation(hour: Int, minute: Int) {
            text += "\(hour):" + (minute < 10 ? "0\(minute)" : "\(minute)")
        }
    }
}

extension SetupText {
    /// "a", "a and b", "a, b and c".
    static func list(_ items: [SetupText]) -> SetupText {
        guard let last = items.last else { return "" }
        guard items.count > 1 else { return last }
        var joined = items[0]
        for item in items.dropFirst().dropLast() { joined = "\(joined), \(item)" }
        return "\(joined) and \(last)"
    }
}
