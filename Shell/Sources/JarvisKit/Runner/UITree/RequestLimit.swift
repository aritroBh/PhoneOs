import Foundation

/// What came of setting the time limit of the requests for a tree.
///
/// Xcode 27's XCTest keeps it in two places: iOS's side, which ends the request, and the runner's
/// own, which stops waiting for the answer. Whether a limit holds shows only when an app hangs, so
/// this says what both sides answered when it was set. The request is used all the same: how deep
/// it reads does not depend on its limit.
public struct RequestLimit: Sendable, Equatable {
    /// The seconds that were asked for.
    public var wanted: Double
    /// Why iOS's side did not take them; `nil` when it did.
    public var refusal: String?
    /// The seconds the runner's own side has now; `nil` when it does not tell.
    public var own: Double?

    public init(wanted: Double, refusal: String?, own: Double?) {
        self.wanted = wanted
        self.refusal = refusal
        self.own = own
    }

    public var holds: Bool { refusal == nil && own == wanted }

    /// For the notes of a look; `nil` when the limit holds.
    public var note: String? {
        guard !holds else { return nil }
        var why = ["\(Self.seconds(wanted)) were asked for"]
        if let refusal { why.append("iOS did not take it (\(refusal))") }
        if let own {
            if own != wanted { why.append("XCTest has \(Self.seconds(own))") }
        } else {
            why.append("XCTest does not say which it has")
        }
        return "the time limit for a tree may not hold: " + why.joined(separator: ", ")
    }

    /// An error as a refusal: its numbers only, because its words can quote the screen.
    public static func words(_ error: NSError) -> String {
        let code = (error.userInfo["accessibility-error"] as? NSNumber).map { ", accessibility \($0.intValue)" }
        return "\(error.domain) \(error.code)\(code ?? "")"
    }

    private static func seconds(_ value: Double) -> String {
        value.isFinite && value == value.rounded() && abs(value) < 1e9 ? "\(Int(value)) s" : "\(value) s"
    }
}
