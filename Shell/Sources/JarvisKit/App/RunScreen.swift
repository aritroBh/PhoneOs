import Foundation
import JarvisCore
import Observation

/// What the run view draws: the state of the run and the Live view's timeline.
///
/// Whoever reads one of the properties is drawn again when it is set, so they are set only when
/// they changed, all in the same turn: one drawing for an event at most, none for an event that
/// changes nothing on the screen. While `isHeld` (Jarvis is in the background and nobody sees
/// it) the events are taken in and nothing is set; `release()` then shows where the run stands
/// in one go. iOS ends background apps that compute too much, and drawing for nobody is the
/// easiest part to leave out.
@MainActor
@Observable
public final class RunScreen {
    public private(set) var live = LiveRun()
    public private(set) var timeline = CoreViewerTimeline.empty
    /// The core's picture of the confirmation that is open (the approval sheet).
    public private(set) var approvalTarget: CoreApprovalTarget?
    /// The Live view's logic; a new one for every run.
    public private(set) var viewer = LiveViewModel()

    /// Where the run stands, also while nothing is shown.
    @ObservationIgnored private var newest = LiveRun()
    @ObservationIgnored public private(set) var isHeld = false

    public init() {}

    /// A run starts, or its view goes: `run` with an empty Live view.
    public func reset(to run: LiveRun = LiveRun(), framesEnabled: Bool = false) {
        newest = run
        viewer = LiveViewModel(framesEnabled: framesEnabled)
        show()
    }

    /// Another state of the run with the Live view as it is.
    public func set(_ run: LiveRun) {
        newest = run
        show()
    }

    /// One event of the run. `feed` hands it to the Live view and says whether that changed (while
    /// remote control is on the same call streams it to the devices that watch).
    public func apply(_ event: RunEvent, feed: (LiveViewModel, RunEvent) -> Bool = { $0.apply($1) }) {
        newest.apply(event)
        _ = feed(viewer, event)
        show()
    }

    /// Nothing is shown from now on.
    public func hold() { isHeld = true }

    /// Shows where the run stands, and every change from now on.
    public func release() {
        isHeld = false
        show()
    }

    private func show() {
        guard !isHeld else { return }
        if live != newest { live = newest }
        let timeline = viewer.timeline
        if self.timeline != timeline { self.timeline = timeline }
        let target = viewer.approvalTarget
        if approvalTarget != target { approvalTarget = target }
    }
}
