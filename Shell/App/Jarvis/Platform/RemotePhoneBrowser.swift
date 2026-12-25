import Combine
import Foundation
import Network

/// Phones on this Wi-Fi that advertise remote control (`_jarvis-remote._tcp`, the phone's
/// listener). Names only; the connection to one is judged like any other.
@MainActor
final class RemotePhoneBrowser: ObservableObject {
    @Published private(set) var names: [String] = []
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
        let browser = NWBrowser(for: .bonjour(type: NetworkRemoteTransport.serviceType, domain: nil), using: parameters)
        // Called on `queue`, not on the main actor: the closure is `@Sendable` and hops to
        // the main actor explicitly.
        browser.browseResultsChangedHandler = { @Sendable [weak self] results, _ in
            let found = results.compactMap { result -> String? in
                if case .service(let name, _, _, _) = result.endpoint { return name }
                return nil
            }
            let sorted = Array(Set(found)).sorted()
            Task { @MainActor [weak self] in
                guard let self, self.look == look else { return }
                self.names = sorted
            }
        }
        browser.start(queue: queue)
        self.browser = browser
    }

    func stop() {
        look += 1
        browser?.cancel()
        browser = nil
        names = []
    }
}
