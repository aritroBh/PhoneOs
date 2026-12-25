import Foundation
import JarvisCore

/// Two cross-platform tools that prove the tool path end to end. The native tools
/// (EventKit, Contacts, …) are in `Tools/Native`.
public enum SampleTools {
    /// `clock_now`: the current date and time as ISO 8601 with the device's time zone, the
    /// weekday, and the dates of the next 7 days. A small model does not add days to a date
    /// reliably, so "Friday" is there to read.
    public static func registerClockNow(
        in registry: ToolRegistry,
        now: @escaping @Sendable () -> Date = Date.init,
        timeZone: TimeZone? = nil
    ) {
        let time = PhoneClock(now: now, timeZone: { timeZone ?? .autoupdatingCurrent })
        registry.register(clockSpec) { _ in
            let now = time.now()
            let today = time.day(of: now)
            let next = (1...7).map { today.adding($0).named }.joined(separator: ", ")
            return "\(time.iso(now)) (\(time.timeZone().identifier)), \(LocalDay.longWeekdayNames[today.weekday]). Next days: \(next)."
        }
    }

    static let clockSpec = ToolSpecs.spec(
        name: "clock_now",
        description: "Today's date, weekday, time and time zone, and the dates of the next 7 days.",
        selfContained: true,
        publicFact: true,
        keywords: [
            "today", "tomorrow", "tonight", "now", "date", "day", "time", "week", "weekend",
            "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
            "morning", "noon", "afternoon", "evening", "next",
        ]
    )

    /// `echo`: returns its `text` argument unchanged.
    public static func registerEcho(in registry: ToolRegistry) {
        let spec = ToolSpecs.spec(
            name: "echo",
            description: "Returns the given text unchanged.",
            params: [ToolSpecs.param("text", .string, "Text to return.")],
            selfContained: true
        )
        registry.register(spec) { arguments in
            guard let text = arguments.string("text") else {
                throw ToolError.invalidArguments("text must be a string")
            }
            return text
        }
    }
}
