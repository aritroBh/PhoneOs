import Foundation

/// What a nearly empty battery means for a run.
///
/// What a schedule or an automation starts can wait: nobody may be there to plug the charger in, and
/// a phone that is empty in the morning is worse than a workflow that did not run. So below `low`
/// percent without a charger it does not begin. The owner is told once, and can start it by hand.
/// What somebody asks for always begins, and what has begun goes on; Ask only says how things are.
public enum BatteryRule {
    /// Percent. iOS warns for the last time at ten.
    public static let low = 10

    /// A level that iOS does not say, or a phone that may be charging, holds nothing back.
    public static func isLow(_ now: DeviceState) -> Bool {
        guard let percent = now.batteryPercent else { return false }
        return percent < low && now.power == .battery
    }

    /// Why a run does not begin now; `nil` when it may. Asked before every start, like everything
    /// else a run needs (`TaskCenter`'s `missing`). The battery is read only when it matters.
    public static func block(_ origin: TaskOrigin, _ unasked: UnaskedRun?, device: any DevicePort) async -> ReadinessBlock? {
        // A task of a workflow belongs to a run that has begun.
        guard origin.workflow == nil, unasked?.startsByItself == true, isLow(await device.battery()) else { return nil }
        return blocked
    }

    static let blocked = ReadinessBlock(use: .task, missing: [
        ReadinessRow(id: .battery, title: "Battery", noun: "the battery", purpose: "Nothing that starts by itself empties the phone.",
                     needs: ReadinessNeeds(), state: .unavailable("The battery is below \(low) percent and no charger is connected. You can start it by hand.")),
    ])

    /// The line on Ask; `nil` when there is nothing to say.
    public static func line(_ now: DeviceState) -> String? {
        if isLow(now), let percent = now.batteryPercent {
            return "The battery is at \(max(percent, 0)) percent. Connect the charger. Until then no workflow starts by itself."
        }
        return now.lowPowerMode ? "Low Power Mode is on, so Jarvis can be slower." : nil
    }
}

extension ReadinessBlock {
    /// It is only the battery (`BatteryRule`): nothing has to be set up.
    public var isLowBattery: Bool { missing.allSatisfy { $0.id == .battery } }
}

extension UnaskedRun {
    /// A time or an event of iOS began it, and nobody waits for it.
    var startsByItself: Bool {
        switch self {
        // (A shortcut the owner taps looks the same to Jarvis as an automation.)
        case .schedule, .shortcut: true
        // Somebody has just asked: through Siri, another device or the microphone, or while the task
        // before it ran. What goes on has begun already.
        case .siri, .device, .voice, .next, .goingOn: false
        }
    }
}
