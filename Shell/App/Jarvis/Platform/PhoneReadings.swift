import AVFoundation
import Foundation
import os
import Speech
import UserNotifications
import JarvisKit

/// What the setup reads from this phone. Reading only: none of these makes iOS ask anything.
enum PhoneReadings {
    static func room() -> PhoneRoom {
        let home = URL(fileURLWithPath: NSHomeDirectory())
        let free = (try? home.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?
            .volumeAvailableCapacityForImportantUsage
        // 0 means that the system does not say (the simulator).
        let memory = os_proc_available_memory()
        return PhoneRoom(freeStorage: free, freeMemory: memory > 0 ? Int64(memory) : nil)
    }

    /// Whether this build tells iOS that it works in the background (Info.plist).
    static func background() -> BackgroundReadiness {
        let modes = Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String] ?? []
        return modes.contains("audio") ? .possible : .notBuiltIn
    }
}

extension VoiceAdapters {
    /// What stands between the owner and a spoken task, without asking.
    static func readiness() -> VoiceReadiness {
        guard let recognizer = SFSpeechRecognizer(locale: locale), recognizer.supportsOnDeviceRecognition else { return .notOnThisPhone }
        let speech = SFSpeechRecognizer.authorizationStatus()
        let microphone = AVAudioApplication.shared.recordPermission
        if speech == .restricted { return .blocked }
        if microphone == .denied { return .microphoneOff }
        if speech == .denied { return .speechOff }
        return speech == .authorized && microphone == .granted ? .ready : .notAsked
    }
}

/// The notices before the installation ends, as local notifications. They say when Jarvis stops
/// and nothing about any task.
enum InstallationReminders {
    static func plan(_ reminders: [Installation.Reminder]) async {
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: Installation.reminderIDs)
        // Jarvis is open: what one of them says stands on Ask, or is no longer true.
        center.removeDeliveredNotifications(withIdentifiers: Installation.reminderIDs)
        guard await NotificationPermission.current() == .allowed else { return }
        for reminder in reminders {
            let content = UNMutableNotificationContent()
            content.title = reminder.title.text
            content.body = reminder.body.text
            content.sound = .default
            let at = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: reminder.date)
            try? await center.add(UNNotificationRequest(
                identifier: reminder.id, content: content, trigger: UNCalendarNotificationTrigger(dateMatching: at, repeats: false)
            ))
        }
    }
}
