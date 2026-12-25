import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit

/// A home network for tests: phones that listen on a port at an address and announce
/// themselves by name, and devices that dial. It does what the real one does to remote
/// control: a phone that asks for no port gets another one each time, a port can be taken, an
/// address can change. Every dial is written down, so a test can say who was never contacted.
final class HomeNetwork: Sendable {
    struct Phone {
        var host: String
        var name: String
        let transport: InMemoryRemoteTransport
        /// The port it listens on now.
        var port: UInt16?
        var mark: String?
    }

    private struct State {
        var phones: [Phone] = []
        /// Ports another app holds.
        var taken: Set<UInt16> = []
        var nextFree: UInt16 = 50_000
        var dialled: [RemotePhoneAddress] = []
        var searches = 0
        var announces = true
    }

    private let state = Mutex(State())

    /// Every address a device dialled, in order.
    var dialled: [RemotePhoneAddress] { state.withLock { $0.dialled } }
    /// How often a device looked for its phone.
    var searches: Int { state.withLock { $0.searches } }
    func phone(_ host: String) -> Phone? { state.withLock { $0.phones.first { $0.host == host } } }

    /// The network drops multicast: nobody sees an announcement (many guest and office
    /// networks).
    func blockAnnouncements() { state.withLock { $0.announces = false } }
    /// Another app takes `port` on every phone.
    func take(_ port: UInt16) { _ = state.withLock { $0.taken.insert(port) } }
    /// The router gives the phone at `host` another address.
    func move(_ host: String, to new: String) {
        state.withLock { s in for i in s.phones.indices where s.phones[i].host == host { s.phones[i].host = new } }
    }

    /// The transport of a phone called `name` at `host`, over `transport`.
    func join(_ transport: InMemoryRemoteTransport, host: String, name: String) {
        state.withLock { $0.phones.append(Phone(host: host, name: name, transport: transport)) }
    }

    fileprivate func listen(_ transport: InMemoryRemoteTransport, asked: UInt16?) -> UInt16 {
        state.withLock { s in
            var port = asked ?? 0
            if port == 0 || s.taken.contains(port) {
                port = s.nextFree
                s.nextFree += 1
            }
            for i in s.phones.indices where s.phones[i].transport === transport { s.phones[i].port = port }
            return port
        }
    }

    fileprivate func leave(_ transport: InMemoryRemoteTransport) {
        state.withLock { s in for i in s.phones.indices where s.phones[i].transport === transport { s.phones[i].port = nil } }
    }

    fileprivate func announce(_ transport: InMemoryRemoteTransport, _ mark: String?) {
        state.withLock { s in for i in s.phones.indices where s.phones[i].transport === transport { s.phones[i].mark = mark } }
    }

    fileprivate func dial(_ address: RemotePhoneAddress) -> Phone? {
        state.withLock { s in
            s.dialled.append(address)
            return s.phones.first { phone in
                switch address {
                case .host(let host, let port): phone.host == host && phone.port == port
                case .service(let name): s.announces && phone.port != nil && phone.name == name
                case .inProcess: false
                }
            }
        }
    }

    fileprivate func find(_ isMine: (String) -> Bool) -> RemotePhoneAddress? {
        let seen = state.withLock { s -> [Phone] in
            s.searches += 1
            return s.announces ? s.phones.filter { $0.port != nil } : []
        }
        return seen.first { $0.mark.map(isMine) == true }.map { .service(name: $0.name) }
    }
}

/// A phone's transport on the network: the in-memory one, at an address and a port.
final class NetworkedTransport: RemoteTransport {
    private let inner: RecordingTransport
    private let network: HomeNetwork

    init(_ inner: RecordingTransport, on network: HomeNetwork) {
        self.inner = inner
        self.network = network
    }

    func start(port: UInt16?) -> AsyncStream<RemoteTransportEvent> {
        inner.start(port: network.listen(inner.inner, asked: port))
    }

    func announce(_ mark: String?) { network.announce(inner.inner, mark) }
    func send(_ bytes: Data, to connection: UInt64) { inner.send(bytes, to: connection) }
    func send(_ bytes: Data, to connection: UInt64, written: @escaping @Sendable (Int) -> Void) {
        inner.send(bytes, to: connection, written: written)
    }
    func consumed(_ count: Int, on connection: UInt64) { inner.consumed(count, on: connection) }
    func close(_ connection: UInt64) { inner.close(connection) }
    func stop() {
        network.leave(inner.inner)
        inner.stop()
    }
}

/// A device's side of the network.
struct NetworkDialer: RemoteDialer {
    let network: HomeNetwork

    func dial(_ address: RemotePhoneAddress) async throws -> any RemoteConnection {
        guard let phone = network.dial(address), let port = phone.port, let endpoint = phone.transport.connect() else {
            throw RemoteDialError.unreachable("nothing answers there")
        }
        return Reached(inner: endpoint, reachedAt: .host(phone.host, port: port))
    }

    func find(for time: Duration, _ isMine: @escaping @Sendable (String) -> Bool) async -> RemotePhoneAddress? {
        network.find(isMine)
    }

    private struct Reached: RemoteConnection {
        let inner: InMemoryRemoteEndpoint
        let reachedAt: RemotePhoneAddress?
        var incoming: AsyncStream<Data> { inner.incoming }
        func write(_ bytes: Data) { inner.write(bytes) }
        func close() { inner.close() }
    }
}

/// The way to the phone in this process, which a test can cut without either side being
/// told: the phone has left the Wi-Fi, or iOS has suspended Jarvis there. Bytes vanish both
/// ways and nothing closes.
final class CuttableDialer: RemoteDialer {
    private let transport: InMemoryRemoteTransport
    private let isCut = Mutex(false)
    private let isRefused = Mutex(false)
    private let made = Mutex(0)
    /// While a last byte is held: it, and what the device sent behind it.
    private let held = Mutex<[(InMemoryRemoteEndpoint, Data)]?>(nil)

    init(_ transport: InMemoryRemoteTransport) { self.transport = transport }

    /// Connections opened.
    var dials: Int { made.withLock { $0 } }
    func cut(_ cut: Bool = true) { isCut.withLock { $0 = cut } }
    /// iOS keeps this device out of the local network, or no longer does.
    func refuse(_ refuse: Bool = true) { isRefused.withLock { $0 = refuse } }
    /// The last byte of what a device sends next, and all behind it, arrives only when this is
    /// over: a network may part a request from the ping written in one piece with it.
    func holdLastByte(_ hold: Bool = true) {
        let late = held.withLock { s in defer { s = hold ? [] : nil }; return s ?? [] }
        for (phone, bytes) in late { phone.write(bytes) }
    }

    func dial(_ address: RemotePhoneAddress) async throws -> any RemoteConnection {
        if isRefused.withLock({ $0 }) { throw RemoteDialError.networkRefused }
        guard !isCut.withLock({ $0 }), let endpoint = transport.connect() else {
            throw RemoteDialError.unreachable("no answer")
        }
        made.withLock { $0 += 1 }
        return Wire(endpoint, isUp: { [self] in !isCut.withLock { $0 } }, send: { [self] in send($0, to: endpoint) })
    }

    private func send(_ bytes: Data, to phone: InMemoryRemoteEndpoint) {
        let now = held.withLock { late in
            guard let before = late else { return bytes }
            late = before + [(phone, before.isEmpty ? Data(bytes.suffix(1)) : bytes)]
            return before.isEmpty ? Data(bytes.dropLast()) : Data()
        }
        if !now.isEmpty { phone.write(now) }
    }

    private final class Wire: RemoteConnection {
        private let inner: InMemoryRemoteEndpoint
        private let isUp: @Sendable () -> Bool
        private let send: @Sendable (Data) -> Void
        private let out: AsyncStream<Data>.Continuation
        let incoming: AsyncStream<Data>

        init(_ inner: InMemoryRemoteEndpoint, isUp: @escaping @Sendable () -> Bool, send: @escaping @Sendable (Data) -> Void) {
            self.inner = inner
            self.isUp = isUp
            self.send = send
            (incoming, out) = AsyncStream.makeStream(of: Data.self)
            Task { [inner, out] in
                for await bytes in inner.incoming where isUp() { out.yield(bytes) }
                // A close by the phone is not heard through a cut either.
                if isUp() { out.finish() }
            }
        }

        func write(_ bytes: Data) { if isUp() { send(bytes) } }
        func close() {
            inner.close()
            out.finish()
        }
    }
}
