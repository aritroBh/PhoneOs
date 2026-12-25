import AVFoundation
import Foundation
import Network
import Speech
import UserNotifications
import JarvisKit

/// What the setup reads from this phone. Reading only: none of these makes iOS ask anything.
enum PhoneReadings {
    static func room() -> PhoneRoom {
        PhoneRoom(freeStorage: VolumeStorage().freeBytes(at: URL(fileURLWithPath: NSHomeDirectory())),
                  memoryLimit: ProcessMemory().limitBytes())
    }

    /// Whether this build tells iOS that it works in the background (Info.plist).
    static func background() -> BackgroundReadiness {
        let modes = Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String] ?? []
        return modes.contains("audio") ? .possible : .notBuiltIn
    }

    /// Whether iOS keeps Jarvis out of the local network. iOS says it only about a connection that
    /// was tried, so this tries one to `address`: only after a look there that the owner asked
    /// for went wrong, so it brings up no question of its own. `false` for an address elsewhere,
    /// and when iOS says nothing.
    static func isLocalNetworkRefused(at address: String) async -> Bool {
        guard LocalNetwork.has(address), let url = URL(string: address.trimmingCharacters(in: .whitespacesAndNewlines)), let host = url.host,
              let port = NWEndpoint.Port(rawValue: UInt16(clamping: url.port ?? (url.scheme == "https" ? 443 : 80))) else { return false }
        let connection = NWConnection(host: NWEndpoint.Host(host), port: port, using: .tcp)
        defer { connection.cancel() }
        let states = AsyncStream<NWConnection.State> { stream in
            connection.stateUpdateHandler = { stream.yield($0) }
            connection.start(queue: .global(qos: .userInitiated))
        }
        let refused = Task {
            for await state in states {
                switch state {
                case .waiting where connection.currentPath?.unsatisfiedReason == .localNetworkDenied: return true
                case .ready, .failed, .cancelled: return false
                default: continue
                }
            }
            return false
        }
        // iOS refuses at once. (The look before may have taken three of the check's four seconds.)
        return await value(of: refused, within: .milliseconds(500)) ?? false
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
