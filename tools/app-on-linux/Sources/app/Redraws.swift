import Foundation
import SwiftUI

/// Plays SwiftUI: a screen is drawn again when something it read was set, whatever the new
/// value. What is set in one turn of the main actor makes one drawing of each screen it touches.
@MainActor
final class Redraws {
    typealias Screen = (name: String, read: @MainActor () -> Void)

    private let screens: [Screen]
    private var dirty: Set<Int> = []
    private var isScheduled = false
    private(set) var counts: [String: Int] = [:]
    var total: Int { counts.values.reduce(0, +) }

    init(_ screens: [Screen]) {
        self.screens = screens
        // An `ObservableObject` that published draws every view that holds it.
        ObservableObjectPublisher.onSend = { [weak self] in MainActor.assumeIsolated { self?.mark(Array(screens.indices)) } }
        for screen in screens.indices { draw(screen) }
    }

    func reset() {
        counts = [:]
        ObservableObjectPublisher.sends = 0
    }

    private func mark(_ changed: [Int]) {
        dirty.formUnion(changed)
        guard !isScheduled else { return }
        isScheduled = true
        Task { @MainActor in
            isScheduled = false
            let now = dirty.sorted()
            dirty = []
            for screen in now {
                counts[screens[screen].name, default: 0] += 1
                draw(screen)
            }
        }
    }

    private func draw(_ screen: Int) {
        withObservationTracking(screens[screen].read) { [weak self] in
            Task { @MainActor in self?.mark([screen]) }
        }
    }
}
