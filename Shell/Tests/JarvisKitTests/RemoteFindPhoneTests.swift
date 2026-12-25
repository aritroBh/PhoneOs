import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

// A paired device finds its phone again: after Jarvis was started again there, after the port
// was taken, at another Wi-Fi address, over IPv6, on a network without announcements. And it
// contacts no other phone while it looks. (docs/reviews/2026-12-24/remote.md, REM-1.)

@Suite("A paired device finds its phone again", .timeLimit(.minutes(1)))
@MainActor
struct RemoteFindPhoneTests {
    private static let home = "192.168.1.20"

    private let network = HomeNetwork()

    private func phone(_ name: String, at host: String = home) -> RemoteHarness {
        RemoteHarness(name, network: (network, host))
    }

    /// `c` paired at the address the phone's screen shows, as the owner types it.
    private func paired(_ r: RemoteHarness, at host: String = home, secrets: any SecretStore = InMemorySecretStore())
        async throws -> RemoteControllerModel {
        let c = r.controller(secrets: secrets, dialer: NetworkDialer(network: network))
        r.service.setEnabled(true)
        try await eventually("the listener") { network.phone(host)?.port != nil }
        let port = try #require(network.phone(host)?.port)
        try await r.pair(c, address: .host(host, port: port))
        return c
    }

    private func port(_ host: String = home) throws -> UInt16 { try #require(network.phone(host)?.port) }

    @Test("Jarvis started again on the phone: the device is back by itself")
    func restarted() async throws {
        let r = phone("find-restart")
        defer { r.cleanUp() }
        let c = try await paired(r)
        let before = try port()
        for _ in 0..<2 {
            r.service.setEnabled(false)
            try await eventually("the loss") { !c.state.isConnected }
            r.service.setEnabled(true)
            c.reconnect()
            try await eventually("the device back") { c.state.isConnected }
        }
        #expect(try port() == before, "the phone listens where it was")
        #expect(network.searches == 0, "it was where it was known to be")
        #expect(r.service.devices.count == 1)
    }

    @Test("another app has the port: the phone takes a new one, is found by its announcement, and stays on the new one")
    func portTaken() async throws {
        let r = phone("find-taken")
        defer { r.cleanUp() }
        let secrets = InMemorySecretStore()
        let c = try await paired(r, secrets: secrets)
        let before = try port()
        r.service.setEnabled(false)
        try await eventually("the loss") { !c.state.isConnected }
        network.take(before)
        r.service.setEnabled(true)
        try await eventually("a new port") { network.phone(Self.home)?.port != nil }
        let after = try port()
        #expect(after != before)
        c.reconnect()
        try await eventually("the device back") { c.state.isConnected }
        #expect(c.state.address == .host(Self.home, port: after), "where the phone is now")

        // From here on neither side has to look: the phone keeps the new port, and the device
        // (also after its own relaunch) knows it.
        c.disconnect()
        r.service.setEnabled(false)
        r.service.setEnabled(true)
        let dials = network.dialled.count, searches = network.searches
        let relaunched = r.controller(secrets: secrets, dialer: NetworkDialer(network: network))
        relaunched.activate()
        try await eventually("the relaunched device") { relaunched.state.isConnected }
        #expect(network.dialled.dropFirst(dials) == [.host(Self.home, port: after)])
        #expect(network.searches == searches)
    }

    @Test("the phone has another address: found by its announcement", arguments: ["192.168.1.77", "fe80::1c2f:33ff:fe44:5566%en0", "10.0.0.4"])
    func moved(to host: String) async throws {
        let r = phone("find-moved")
        defer { r.cleanUp() }
        let c = try await paired(r)
        let port = try port()
        network.move(Self.home, to: host)
        c.dropConnectionForTesting()
        try await eventually("the loss") { !c.state.isConnected }
        try await eventually("the device back") { c.state.isConnected }
        #expect(c.state.address == .host(host, port: port))
    }

    @Test("a stranger's phone is never contacted, whatever it is called")
    func strangers() async throws {
        let r = phone("find-mine")
        let stranger = phone("find-stranger", at: "192.168.1.66")
        defer { r.cleanUp(); stranger.cleanUp() }
        let c = try await paired(r)
        // The stranger has a device of their own, so their phone announces a mark too.
        let theirs = try await paired(stranger, at: "192.168.1.66")
        #expect(network.phone("192.168.1.66")?.mark != nil && network.phone("192.168.1.66")?.name == network.phone(Self.home)?.name)
        let known = network.dialled.count

        r.service.setEnabled(false)
        try await eventually("the search to end") { if case .disconnected(let d) = c.state.phase { !d.retrying } else { false } }
        #expect(network.searches > 0, "the scenario")
        let contacted = network.dialled.dropFirst(known)
        #expect(contacted.allSatisfy { if case .host(Self.home, _) = $0 { true } else { false } }, "\(contacted)")
        #expect(theirs.state.isConnected)
    }

    @Test("no announcements on this network: the owner types the new address, and need not pair again")
    func typedAddress() async throws {
        let r = phone("find-typed")
        defer { r.cleanUp() }
        network.blockAnnouncements()
        let secrets = InMemorySecretStore()
        let c = try await paired(r, secrets: secrets)
        let port = try port()
        network.move(Self.home, to: "192.168.1.77")
        c.dropConnectionForTesting()
        try await eventually("the device to give up") { c.state.phase == .disconnected(.init(reason: .gaveUp, retrying: false, attempts: 4)) }

        #expect(c.state.offersNewAddress)

        // A typing mistake costs nothing: the next one works, and what was known is kept.
        c.reconnect(at: .host("192.168.1.78", port: port))
        try await eventually("no phone there") { c.state.phase == .disconnected(.init(reason: .gaveUp, retrying: false, attempts: 4)) }
        #expect(try PairedPhone.decode(#require(try secrets.read(RemoteControllerModel.secretKey))).address == .host(Self.home, port: port))
        c.reconnect(at: .host("192.168.1.77", port: port))
        try await eventually("the device back") { c.state.isConnected }
        #expect(!c.state.offersNewAddress)
        #expect(r.service.devices.count == 1, "no second pairing")
        #expect(try PairedPhone.decode(#require(try secrets.read(RemoteControllerModel.secretKey))).address == .host("192.168.1.77", port: port))
    }

    @Test("the announcement changes when a device is removed: it recognises the phone no longer")
    func markOfARemovedDevice() async throws {
        let r = phone("find-mark")
        defer { r.cleanUp() }
        let mine = InMemorySecretStore(), other = InMemorySecretStore()
        let c = try await paired(r, secrets: mine)
        let second = r.controller(secrets: other, dialer: NetworkDialer(network: network))
        let secondId = try await r.pair(second, address: .host(Self.home, port: try port()))
        func knows(_ secrets: InMemorySecretStore) throws -> Bool {
            let record = try PairedPhone.decode(#require(try secrets.read(RemoteControllerModel.secretKey)))
            return remotePhoneRecognised(credentialsJson: record.credentials, mark: network.phone(Self.home)?.mark ?? "")
        }
        #expect(try knows(mine) && knows(other))
        let mark = network.phone(Self.home)?.mark

        try r.service.revoke(deviceId: secondId)
        #expect(try knows(mine))
        let kept = try #require(network.phone(Self.home)?.mark)
        #expect(kept != mark)
        // Another mark at each start, so that nobody can follow the phone by it.
        r.service.setEnabled(false)
        r.service.setEnabled(true)
        try await eventually("the listener") { network.phone(Self.home)?.port != nil }
        #expect(network.phone(Self.home)?.mark != kept)
        #expect(try knows(mine))
        _ = c
    }

    @Test("a phone that looks for others leaves itself out, by its mark: most phones have the same name")
    func ownAnnouncement() async throws {
        let r = phone("find-own")
        defer { r.cleanUp() }
        r.service.setEnabled(true)
        try await eventually("the listener") { network.phone(Self.home)?.port != nil }
        let mark = try #require(network.phone(Self.home)?.mark)
        #expect(r.service.announcedMark == mark)
        let found: [(name: String, mark: String?)] = [("iPhone (2)", "another phone's"), ("iPhone", mark), ("iPad", nil)]
        #expect(RemoteAnnouncement.others(found, own: r.service.announcedMark) == ["iPad", "iPhone (2)"])
        r.service.setEnabled(false)
        #expect(r.service.announcedMark == nil)
        #expect(RemoteAnnouncement.others(found, own: nil).count == 3)
    }

    @Test("a port that cannot be stored costs nothing but the port")
    func portNotStored() async throws {
        let r = phone("find-unstored")
        defer { r.cleanUp() }
        r.secrets.failWrites.withLock { $0 = true }
        r.service.setEnabled(true)
        try await eventually("the listener") { if case .listening = r.service.status { true } else { false } }
        #expect(!r.service.changesUnsaved, "no device is affected")
    }
}

@Suite("The phone's port and address, written down")
struct RemotePortAndAddressTests {
    @Test("the listener asks for its last port, a few times, then takes any, and keeps that one")
    func ports() {
        var p = ListenerPortPolicy(known: 51_234)
        for _ in 0..<ListenerPortPolicy.tries {
            #expect(p.port == 51_234)
            p.portIsBusy()
        }
        #expect(p.port == nil)
        p.portIsBusy()
        #expect(p.port == nil, "any port again, never the busy one")
        p.isListening(on: 60_412)
        #expect(p.port == 60_412)
        p.portIsBusy()
        #expect(p.port == 60_412, "the count starts again once it listened")
        #expect(ListenerPortPolicy(known: nil).port == nil)
    }

    @Test("an address that was reached can be read and dialled again", arguments: [
        ([192, 168, 1, 20], nil, "192.168.1.20"),
        ([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 10, 0, 0, 4], nil, "10.0.0.4"),
        ([0xFE, 0x80, 0, 0, 0, 0, 0, 0, 0x1C, 0x2F, 0x33, 0xFF, 0xFE, 0x44, 0x05, 0x66], "en0", "fe80::1c2f:33ff:fe44:566%en0"),
        ([0xFD, 0, 0, 1, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0], "en0", "fd00:1:0:0:2::"),
        ([0xFD, 0, 0, 1, 0, 0, 0, 3, 0, 2, 0, 4, 0, 5, 0, 6], nil, "fd00:1:0:3:2:4:5:6"),
        ([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], nil, "::1"),
    ] as [([UInt8], String?, String)])
    func reached(bytes: [UInt8], zone: String?, text: String) throws {
        #expect(RemotePhoneAddress.reached(bytes, zone: zone, port: 51_234) == .host(text, port: 51_234))
        // What is written is read back as the same address, and is taken where addresses are typed.
        let read = RemotePhoneAddress.ipv4Bytes(text) ?? RemotePhoneAddress.ipv6Bytes(text)
        #expect(read == bytes || bytes.suffix(4) == ArraySlice(read ?? []))
        #expect(RemotePhoneAddress.parse(host: text, port: "51234") == .success(.host(text, port: 51_234)))
    }

    @Test("a link-local address without its interface, or no address at all, is not kept")
    func notDiallable() {
        let linkLocal: [UInt8] = [0xFE, 0x80] + Array(repeating: 0, count: 13) + [1]
        #expect(RemotePhoneAddress.reached(linkLocal, zone: nil, port: 1) == nil)
        #expect(RemotePhoneAddress.reached(linkLocal, zone: "", port: 1) == nil)
        #expect(RemotePhoneAddress.reached([], zone: nil, port: 1) == nil)
    }
}
