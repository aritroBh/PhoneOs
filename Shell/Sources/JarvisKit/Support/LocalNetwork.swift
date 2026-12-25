import Foundation

/// Addresses an app can reach without iOS asking about the local network: those of this phone.
public enum ThisPhone {
    /// Whether `address` (a URL) names this phone itself. Anything else, a name that cannot be
    /// told included, counts as elsewhere: then Jarvis does not connect by itself.
    public static func has(_ address: String) -> Bool {
        ["127.0.0.1", "localhost", "::1", "[::1]"].contains(AddressHost.of(address))
    }
}

/// Addresses for which iOS asks the owner about the local network, as far as an address says
/// where it leads: a private one, or a name that only the owner's own network knows.
public enum LocalNetwork {
    /// Whether `address` (a URL) leads there. This phone itself does not.
    public static func has(_ address: String) -> Bool {
        let host = AddressHost.of(address)
        return !host.isEmpty && !ThisPhone.has(address) && has(host: host)
    }

    static func has(host: String) -> Bool {
        if let bytes = AddressHost.ipv4(host) {
            return bytes[0] != 127 && PeerAddressPolicy.decide(address: bytes, pathIsCellular: nil) == .accept
        }
        // Link-local (fe80::/10) and unique-local (fc00::/7) addresses.
        if host.contains(":") { return ["fe8", "fe9", "fea", "feb", "fc", "fd"].contains { host.hasPrefix($0) } }
        return !host.contains(".") || [".local", ".lan", ".home.arpa"].contains { host.hasSuffix($0) }
    }

    /// Whether a listener or a look for phones was answered with this DNS error because iOS keeps
    /// the app out of the local network (kDNSServiceErr_PolicyDenied; Apple's TN3179): the owner
    /// said no, or has not answered yet.
    public static func isRefusal(dnsError code: Int32) -> Bool { code == -65_570 }

    /// For the owner: what it is, and where the switch is.
    public static let refusedText = "iOS does not let Jarvis into your network. Switch it on in Settings > Privacy & Security > Local Network."
}

/// The host of a URL the owner typed, in lower case and without the brackets of an IPv6 address.
private enum AddressHost {
    static func of(_ address: String) -> String {
        let host = URL(string: address.trimmingCharacters(in: .whitespacesAndNewlines))?.host?.lowercased() ?? ""
        return host.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
    }

    static func ipv4(_ host: String) -> [UInt8]? {
        let parts = host.split(separator: ".", omittingEmptySubsequences: false).map { UInt8($0) }
        return parts.count == 4 && !parts.contains(nil) ? parts.compactMap { $0 } : nil
    }
}
