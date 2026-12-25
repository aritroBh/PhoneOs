import Foundation
import Testing
@testable import JarvisKit

/// What the owner is told about a model server (PRIV-8).
@Suite("Model server: an address that others can read along is named", .timeLimit(.minutes(1)))
struct ModelServerTextTests {
    @Test("not encrypted and over the network: said before it is used, and while it is", arguments: [
        "http://192.168.1.20:8080", " http://mac.local:8080/v1 ", "HTTP://10.0.0.5", "http://[fe80::1]:8080", "http://models.example",
        "http://127.models.example", "http://127.0.0.1.example",
    ])
    func readable(_ address: String) {
        #expect(ModelServerText.warning(for: address)?.contains("not encrypted") == true)
        #expect(ModelServerText.inUse(address).contains("not encrypted"))
    }

    @Test("encrypted, this iPhone itself, or no address yet: nothing to say", arguments: [
        "https://192.168.1.20:8443", "HTTPS://models.example/v1", "http://127.0.0.1:8080", "http://localhost:8080", "http://[::1]:8080",
        "", "http://", "192.168.1.20:8080", "ftp://10.0.0.5",
    ])
    func fine(_ address: String) {
        #expect(ModelServerText.warning(for: address) == nil)
        #expect(ModelServerText.inUse(address) == "Runs on a server. The text of your screen leaves this iPhone.")
    }

    @Test("the address Jarvis starts with is this iPhone")
    func initial() {
        #expect(ModelServerText.warning(for: JarvisSettings().modelBaseURL) == nil)
    }
}
