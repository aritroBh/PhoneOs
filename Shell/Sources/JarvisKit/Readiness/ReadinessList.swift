import Foundation
import Observation

/// Every check and what it found last. Looking is concurrent: each check has its own time
/// limit, a slow one never holds back the others, and each result shows as soon as it is there.
/// A view that reads `report` is drawn again when it changed.
@MainActor
@Observable
public final class ReadinessList {
    public private(set) var report: ReadinessReport
    /// Called after every change of `report`.
    @ObservationIgnored public var onChange: (@MainActor () -> Void)?

    private let checks: [any ReadinessCheck]
    /// The look that is under way at a check. A check is never looked at twice at the same
    /// time: a second request waits for the first one's answer, and a look that hangs is not
    /// joined by another one every time the page asks again.
    @ObservationIgnored private var looks: [ReadinessCheckID: Task<Void, Never>] = [:]

    public init(checks: [any ReadinessCheck]) {
        self.checks = checks
        report = ReadinessReport(rows: checks.map { ReadinessRow($0) })
    }

    /// Looks at `ids` (`nil`: at every check) and returns the report when each has answered or
    /// used up its time. A check that did not answer counts as not ready (`unanswered`); should
    /// its answer still come, it shows then.
    @discardableResult
    public func look(at ids: Set<ReadinessCheckID>? = nil) async -> ReadinessReport {
        let chosen = checks.filter { ids?.contains($0.id) ?? true }
        // All of them start before the first is waited for.
        let waits = chosen.map { check in
            let look = looks[check.id] ?? begin(check)
            return Task { @MainActor [weak self] in
                if await value(of: look, within: check.timeLimit) == nil { self?.found(check.unanswered, for: check.id) }
            }
        }
        for wait in waits { await wait.value }
        return report
    }

    /// Looks at everything `use` needs, now, and says why it does not start; `nil` when it may.
    public func block(for use: ReadinessUse) async -> ReadinessBlock? {
        await look(at: Set(report.required(for: use).map(\.id)))
        return report.block(for: use)
    }

    /// The owner tapped the action of check `id`: iOS's question comes up or the work starts,
    /// then the check is looked at again. Opening a page or the Settings app is the app's own
    /// part; for those this only looks again.
    public func act(on id: ReadinessCheckID) async {
        guard let check = checks.first(where: { $0.id == id }), let action = report[id]?.state.action else { return }
        switch action.kind {
        case .systemQuestion, .work: await check.act(action)
        case .page, .systemSettings, .lookAgain: break
        }
        // A look that began before the owner's answer may still report what was before it.
        if let before = looks[id] { _ = await value(of: before, within: check.timeLimit) }
        await look(at: [id])
    }

    /// Takes over what somebody else found out about check `id` meanwhile (the app keeps an eye on
    /// the runner while it is in front).
    public func note(_ state: ReadinessState, for id: ReadinessCheckID) {
        found(state, for: id)
    }

    private func begin(_ check: any ReadinessCheck) -> Task<Void, Never> {
        let look = Task { @MainActor [weak self] in
            let state = await check.look()
            self?.looks[check.id] = nil
            self?.found(state, for: check.id)
        }
        looks[check.id] = look
        return look
    }

    private func found(_ state: ReadinessState, for id: ReadinessCheckID) {
        guard let i = report.rows.firstIndex(where: { $0.id == id }),
              report.rows[i].state != state || !report.rows[i].looked else { return }
        report.rows[i].state = state
        report.rows[i].looked = true
        onChange?()
    }
}
