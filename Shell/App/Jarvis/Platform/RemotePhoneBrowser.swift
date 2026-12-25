import Combine
import Foundation
import JarvisKit
import Network

/// Phones on this Wi-Fi that advertise remote control (`_jarvis-remote._tcp`, the phone's
/// listener). What they announce only; the connection to one is judged like any other.
@MainActor
final class RemotePhoneBrowser: ObservableObject {
    /// This phone itself is among them while its Remote control is on (`RemoteAnnouncement.others`).
    @Published private(set) var found: [(name: String, mark: String?)] = []
    /// iOS keeps Jarvis out of the local network, so the list stays empty.
    @Published private(set) var isRefused = false
    private var browser: NWBrowser?
    /// Counts the looks around: what one found that has ended meanwhile is not shown.
    private var look = 0
    private let queue = DispatchQueue(label: "dev.jarvis.remote.browser")

    func start() {
        guard browser == nil else { return }
        let parameters = NWParameters()
        parameters.includePeerToPeer = false
        parameters.prohibitedInterfaceTypes = [.cellular]
        look += 1
        let look = self.look
        let browser = NWBrowser(for: .bonjourWithTXTRecord(type: NetworkRemoteTransport.serviceType, domain: nil), using: parameters)
        // Called on `queue`, not on the main actor: the closure is `@Sendable` and hops to
        // the main actor explicitly.
        browser.browseResultsChangedHandler = { @Sendable [weak self] results, _ in
            let found = results.compactMap { result -> (name: String, mark: String?)? in
                guard case .service(let name, _, _, _) = result.endpoint else { return nil }
                guard case .bonjour(let record) = result.metadata else { return (name, nil) }
                return (name, record.dictionary[RemoteAnnouncement.markKey])
            }
            Task { @MainActor [weak self] in
                guard let self, self.look == look else { return }
                self.found = found
            }
        }
        browser.stateUpdateHandler = { @Sendable [weak self] state in
            let refused: Bool
            switch state {
            case .ready: refused = false
            case .waiting(let error), .failed(let error): refused = LocalNetwork.isRefusal(error)
            default: return
            }
            Task { @MainActor [weak self] in
                guard let self, self.look == look else { return }
                self.isRefused = refused
            }
        }
        browser.start(queue: queue)
        self.browser = browser
    }

    func stop() {
        look += 1
        browser?.cancel()
        browser = nil
        found = []
        isRefused = false
    }
}
