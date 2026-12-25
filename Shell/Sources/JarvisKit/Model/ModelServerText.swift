import Foundation

/// What the owner is told about a model server at an address, before and while it is used: every
/// step sends it the text of the screen.
public enum ModelServerText {
    /// Before it is chosen.
    public static let note = "With a server, the text of every screen Jarvis works on leaves this iPhone and goes there. "
        + "Use only a server that is yours. Any that is compatible with OpenAI's works."

    /// What is to be said of this address besides; `nil` when it is encrypted, this iPhone itself,
    /// or not an address yet.
    public static func warning(for address: String) -> String? {
        guard isReadableOnTheWay(address) else { return nil }
        return "This address is not encrypted: others in the same network could read along. Use one with https://, or only a network that is yours alone."
    }

    /// While it is in use.
    public static func inUse(_ address: String) -> String {
        "Runs on a server. The text of your screen leaves this iPhone"
            + (isReadableOnTheWay(address) ? ", and is not encrypted on the way." : ".")
    }

    /// Whether what goes to `address` crosses a network as anybody there can read it.
    static func isReadableOnTheWay(_ address: String) -> Bool {
        guard let url = URL(string: address.trimmingCharacters(in: .whitespacesAndNewlines)), url.scheme?.lowercased() == "http",
              let host = url.host?.lowercased(), !host.isEmpty else { return false }
        let bare = host.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        // The whole of 127.x.x.x is this iPhone; a name may begin the same way.
        let numbers = bare.split(separator: ".", omittingEmptySubsequences: false).map { UInt8($0) }
        let isLoopback = numbers.count == 4 && numbers[0] == 127 && !numbers.contains(nil)
        return bare != "localhost" && !isLoopback && bare != "::1"
    }
}
