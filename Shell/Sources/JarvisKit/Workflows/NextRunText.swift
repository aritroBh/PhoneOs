import Foundation

/// When a workflow runs next, for the list and its page: "today 5:30 PM", "tomorrow 7:00 AM",
/// "Friday 8:00 AM".
public enum NextRunText {
    /// `minutes`: as `WorkflowLibrary.minutesUntilNextRun` counts them, on the wall clock (the
    /// core knows no clock changes). They are therefore gone by day and time of day: added to
    /// `now` as elapsed time they are an hour off across the night the clocks change. A time
    /// that night skips reads as the first one after it, when the scheduler runs it.
    public static func format(minutes: UInt32, now: Date = Date(), calendar: Calendar = .current, locale: Locale = .current) -> String {
        let target = Int(LocalTime(date: now, calendar: calendar).minuteOfDay) + Int(minutes)
        let (days, minute) = target.quotientAndRemainder(dividingBy: 1_440)
        guard let day = calendar.date(byAdding: .day, value: days, to: now),
              let date = calendar.date(bySettingHour: minute / 60, minute: minute % 60, second: 0, of: day) else { return "" }
        var clock = Date.FormatStyle(date: .omitted, time: .shortened, locale: locale, calendar: calendar)
        clock.timeZone = calendar.timeZone
        let time = date.formatted(clock)
        switch days {
        case 0: return "today \(time)"
        case 1: return "tomorrow \(time)"
        default:
            var weekday = Date.FormatStyle(locale: locale, calendar: calendar).weekday(.wide)
            weekday.timeZone = calendar.timeZone
            return "\(date.formatted(weekday)) \(time)"
        }
    }
}
