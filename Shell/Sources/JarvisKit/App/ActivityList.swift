import Foundation

/// The past tasks as Activity lists them: by day, newest first, a workflow's sessions with the
/// workflow. Made once when the history changed, so drawing and scrolling the list looks
/// nothing up, sorts nothing and formats only the days on the screen.
public struct ActivityList: Sendable, Equatable {
    /// A task, or a workflow run with its sessions.
    public struct Row: Sendable, Equatable, Identifiable {
        public let record: TaskRecord
        /// In the order they ran; empty for a task.
        public let sessions: [TaskRecord]
        public var id: String { record.id }
    }

    /// Some of a day's rows. The list makes its views a slice at a time, when they come near the
    /// screen: a day can have more tasks than can be made between two display frames.
    public struct Slice: Sendable, Equatable, Identifiable {
        public let rows: ArraySlice<Row>
        /// The day's card begins, or ends, with this one.
        public let isFirst: Bool
        public let isLast: Bool
        public var id: String { rows.first?.id ?? "" }
    }

    /// Rows in a slice: a screen shows about as many.
    static let sliceLength = 6

    public struct Day: Sendable, Equatable, Identifiable {
        /// The day's first moment.
        public let start: Date
        public fileprivate(set) var rows: [Row]
        public var id: Date { start }

        public var slices: [Slice] {
            stride(from: 0, to: rows.count, by: ActivityList.sliceLength).map { at in
                let end = min(at + ActivityList.sliceLength, rows.count)
                return Slice(rows: rows[at..<end], isFirst: at == 0, isLast: end == rows.count)
            }
        }

        /// "Today", "Yesterday" or the date. Not kept: today's day is yesterday's tomorrow.
        public func title(now: Date = Date(), calendar: Calendar = .current) -> String {
            if calendar.isDate(start, inSameDayAs: now) { return "Today" }
            if let before = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(start, inSameDayAs: before) {
                return "Yesterday"
            }
            return start.formatted(date: .abbreviated, time: .omitted)
        }
    }

    public let days: [Day]
    public var isEmpty: Bool { days.isEmpty }

    /// Nothing done yet.
    public init() { days = [] }

    /// `history` newest first, as the store keeps it. A day appears once, where its newest
    /// entry is, also when an entry stands out of order (a clock that was wrong, a task cut off
    /// by a restart).
    public init(_ history: [TaskRecord], calendar: Calendar = .current) {
        let sessions = Dictionary(history.lazy.filter(\.isWorkflowSession).map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        var days: [Day] = []
        var places: [Date: Int] = [:]
        // The day of the entry before: nearly always the next one's too, and telling that takes
        // two comparisons where the calendar takes microseconds.
        var current: (range: DateInterval, place: Int)?
        for record in history where !record.isWorkflowSession {
            let row = Row(record: record, sessions: (record.sessionIds ?? []).compactMap { sessions[$0] })
            if let day = current, day.range.start <= record.finishedAt, record.finishedAt < day.range.end {
                days[day.place].rows.append(row)
                continue
            }
            let range = calendar.dateInterval(of: .day, for: record.finishedAt) ?? DateInterval(start: record.finishedAt, duration: 0)
            let place = places[range.start] ?? days.count
            if place == days.count {
                places[range.start] = place
                days.append(Day(start: range.start, rows: [row]))
            } else {
                days[place].rows.append(row)
            }
            current = (range, place)
        }
        self.days = days
    }
}
