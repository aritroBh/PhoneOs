import ActivityKit
import AlarmKit
import AppIntents
@preconcurrency import Contacts
import CoreLocation
@preconcurrency import EventKit
import Foundation
@preconcurrency import MapKit
@preconcurrency import MediaPlayer
import SwiftUI
import UIKit
import JarvisKit

// Apple's frameworks behind the native tools (JarvisKit/Tools/Native): calendar, reminders,
// contacts, alarms, the music library, the place, the device, links out. They read and write
// what they are told and decide nothing. Mac-only: not compiled on Linux.
//
// iOS asks the owner for a permission in `PhonePermissions.request` and nowhere else. Several of
// these frameworks ask by themselves when they are used without one, so each adapter looks first
// and refuses: no question of iOS comes up in the middle of a task.

@MainActor
enum NativeToolAdapters {
    static func ports() -> NativePorts {
        let store = EventStore()
        let places = PlaceReader()
        return NativePorts(
            permissions: PhonePermissions(store: store, places: places), calendar: store, reminders: store,
            contacts: PhoneContacts(), alarms: PhoneAlarms(), music: PhoneMusic(), location: places,
            device: PhoneDevice(), links: AppLinkOpener()
        )
    }
}

/// Why the phone did not do it, for the model and the owner.
private struct PhoneRefusal: Error, CustomStringConvertible {
    let description: String

    init(_ description: String) {
        self.description = description
    }

    /// Runs `body`; an error of Apple's leaves it in the words the phone would show.
    static func explaining<T>(_ body: () throws -> T) throws -> T {
        do {
            return try body()
        } catch let refusal as PhoneRefusal {
            throw refusal
        } catch {
            throw PhoneRefusal(error.localizedDescription)
        }
    }

    static func unless(_ permission: ConnectionPermission, _ what: String) throws {
        if !permission.allows { throw PhoneRefusal("iOS does not let Jarvis use \(what)") }
    }
}

// MARK: - Permissions

private struct PhonePermissions: PermissionPort {
    let store: EventStore
    let places: PlaceReader

    func state(of group: ConnectionGroup) async -> ConnectionPermission {
        switch group {
        case .calendar: Self.events
        case .reminders: Self.reminders
        case .contacts: Self.contacts
        case .alarms: Self.alarms
        case .music: Self.music
        case .location: await places.permission
        case .device, .shortcuts: .notNeeded
        }
    }

    func request(_ group: ConnectionGroup) async -> ConnectionPermission {
        // What each of them answers is read again below: iOS's own record is what counts.
        switch group {
        case .calendar: await store.askForEvents()
        case .reminders: await store.askForReminders()
        case .contacts: _ = try? await CNContactStore().requestAccess(for: .contacts)
        case .alarms: _ = try? await AlarmManager.shared.requestAuthorization()
        case .music:
            await withCheckedContinuation { (asked: CheckedContinuation<Void, Never>) in
                MPMediaLibrary.requestAuthorization { @Sendable _ in asked.resume() }
            }
        case .location: await places.ask()
        case .device, .shortcuts: break
        }
        return await state(of: group)
    }

    static var events: ConnectionPermission { read(EKEventStore.authorizationStatus(for: .event)) }

    static var reminders: ConnectionPermission { read(EKEventStore.authorizationStatus(for: .reminder)) }

    private static func read(_ status: EKAuthorizationStatus) -> ConnectionPermission {
        switch status {
        case .notDetermined: .notAsked
        case .restricted: .restricted
        case .fullAccess: .allowed
        // "Add Events Only": Jarvis would find an empty calendar and say so.
        case .denied, .writeOnly: .denied
        @unknown default: .denied
        }
    }

    static var contacts: ConnectionPermission {
        switch CNContactStore.authorizationStatus(for: .contacts) {
        case .notDetermined: .notAsked
        case .restricted: .restricted
        case .denied: .denied
        case .authorized: .allowed
        case .limited: .partly
        @unknown default: .denied
        }
    }

    static var alarms: ConnectionPermission {
        switch AlarmManager.shared.authorizationState {
        case .notDetermined: .notAsked
        case .denied: .denied
        case .authorized: .allowed
        @unknown default: .denied
        }
    }

    static var music: ConnectionPermission {
        switch MPMediaLibrary.authorizationStatus() {
        case .notDetermined: .notAsked
        case .restricted: .restricted
        case .denied: .denied
        case .authorized: .allowed
        @unknown default: .denied
        }
    }
}

// MARK: - Calendar and reminders

/// The owner's calendars and reminders. EventKit's objects belong to the store they came from
/// and are not made for several threads: they stay inside this actor, copies leave it.
private actor EventStore: CalendarPort, RemindersPort {
    private lazy var store = EKEventStore()
    /// EventKit takes dates in parts in this calendar only (it raises an exception otherwise).
    /// Made anew each time: the phone may have travelled to another time zone since.
    private static var gregorian: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        return calendar
    }

    func askForEvents() async {
        await withCheckedContinuation { (asked: CheckedContinuation<Void, Never>) in
            store.requestFullAccessToEvents { @Sendable _, _ in asked.resume() }
        }
    }

    func askForReminders() async {
        await withCheckedContinuation { (asked: CheckedContinuation<Void, Never>) in
            store.requestFullAccessToReminders { @Sendable _, _ in asked.resume() }
        }
    }

    // MARK: Events

    func events(from start: Date, to end: Date) throws -> [CalendarEvent] {
        try PhoneRefusal.unless(PhonePermissions.events, "Calendar")
        return found(from: start, to: end).map(Self.copy)
    }

    func calendars() throws -> [String] {
        try PhoneRefusal.unless(PhonePermissions.events, "Calendar")
        return changeableCalendars.map(\.title)
    }

    private var changeableCalendars: [EKCalendar] { store.calendars(for: .event).filter(\.allowsContentModifications) }

    func add(_ event: NewCalendarEvent) throws -> CalendarEvent {
        try PhoneRefusal.unless(PhonePermissions.events, "Calendar")
        let into = event.calendar.map { name in changeableCalendars.first { $0.title == name } } ?? store.defaultCalendarForNewEvents
        guard let calendar = into else {
            throw PhoneRefusal(event.calendar.map { "there is no calendar “\($0)” that can be added to" } ?? "this iPhone has no calendar for new events")
        }
        let new = EKEvent(eventStore: store)
        new.calendar = calendar
        new.title = event.title
        new.isAllDay = event.allDay
        new.startDate = event.start
        // An all-day event ends within its last day; `end` is the first moment after it.
        new.endDate = event.allDay ? event.end.addingTimeInterval(-1) : event.end
        // Without a time zone the event would move along when the phone travels.
        if !event.allDay { new.timeZone = .current }
        new.location = event.place
        new.notes = event.notes
        return try PhoneRefusal.explaining {
            try store.save(new, span: .thisEvent, commit: true)
            return Self.copy(new)
        }
    }

    func delete(_ event: CalendarEvent) throws {
        try PhoneRefusal.unless(PhonePermissions.events, "Calendar")
        // Looked up by its time as well: every occurrence of a repeating event has the same
        // identifier. (A second on both sides, for an event without a length.)
        guard let meant = found(from: event.start.addingTimeInterval(-1), to: event.end.addingTimeInterval(1))
            .first(where: { Self.copy($0) == event }) else {
            throw PhoneRefusal("the event is not in the calendar any more, or it was changed")
        }
        try PhoneRefusal.explaining { try store.remove(meant, span: .thisEvent, commit: true) }
    }

    private func found(from start: Date, to end: Date) -> [EKEvent] {
        store.events(matching: store.predicateForEvents(withStart: start, end: end, calendars: nil))
    }

    private static func copy(_ event: EKEvent) -> CalendarEvent {
        let start: Date = event.startDate
        var end: Date = event.endDate
        if event.isAllDay {
            // EventKit gives a moment within the last day.
            let lastDay = gregorian.startOfDay(for: max(start, end.addingTimeInterval(-1)))
            end = gregorian.date(byAdding: .day, value: 1, to: lastDay) ?? end
        }
        return CalendarEvent(
            id: event.eventIdentifier ?? event.calendarItemIdentifier, title: event.title ?? "", start: start, end: end,
            allDay: event.isAllDay, place: event.location, notes: event.notes, calendar: event.calendar?.title ?? "",
            repeats: event.hasRecurrenceRules, canChange: event.calendar?.allowsContentModifications ?? false,
            invited: event.hasAttendees ? (event.attendees ?? []).filter { !$0.isCurrentUser }.count : 0,
            isOwners: event.organizer?.isCurrentUser ?? true
        )
    }

    // MARK: Reminders

    func open() async throws -> [ReminderItem] {
        try PhoneRefusal.unless(PhonePermissions.reminders, "Reminders")
        let predicate = store.predicateForIncompleteReminders(withDueDateStarting: nil, ending: nil, calendars: nil)
        let reminders: [ReminderItem]? = await withCheckedContinuation { read in
            store.fetchReminders(matching: predicate) { @Sendable found in read.resume(returning: found?.map(Self.copy)) }
        }
        guard let reminders else { throw PhoneRefusal("iOS did not hand the reminders over") }
        return reminders
    }

    func lists() throws -> [String] {
        try PhoneRefusal.unless(PhonePermissions.reminders, "Reminders")
        return changeableLists.map(\.title)
    }

    func add(title: String, due: ReminderItem.Due?, list: String?, notes: String?) throws -> ReminderItem {
        try PhoneRefusal.unless(PhonePermissions.reminders, "Reminders")
        let into = list.map { name in changeableLists.first { $0.title == name } } ?? store.defaultCalendarForNewReminders()
        guard let into else {
            throw PhoneRefusal(list.map { "there is no list “\($0)” that can be added to" } ?? "this iPhone has no list for new reminders")
        }
        let new = EKReminder(eventStore: store)
        new.calendar = into
        new.title = title
        new.notes = notes
        if let due {
            let parts = Self.parts(of: due)
            // iOS wants a start with every due date.
            new.startDateComponents = parts
            new.dueDateComponents = parts
            if case .time(let moment) = due { new.addAlarm(EKAlarm(absoluteDate: moment)) }
        }
        return try PhoneRefusal.explaining {
            try store.save(new, commit: true)
            return Self.copy(new)
        }
    }

    func complete(_ reminder: ReminderItem) throws {
        try PhoneRefusal.unless(PhonePermissions.reminders, "Reminders")
        guard let meant = store.calendarItem(withIdentifier: reminder.id) as? EKReminder else {
            throw PhoneRefusal("the reminder is not there any more")
        }
        meant.isCompleted = true
        try PhoneRefusal.explaining { try store.save(meant, commit: true) }
    }

    private var changeableLists: [EKCalendar] { store.calendars(for: .reminder).filter(\.allowsContentModifications) }

    private static func copy(_ reminder: EKReminder) -> ReminderItem {
        ReminderItem(id: reminder.calendarItemIdentifier, title: reminder.title ?? "", due: due(reminder.dueDateComponents),
                     list: reminder.calendar?.title ?? "", repeats: reminder.hasRecurrenceRules)
    }

    /// Without an hour a reminder is due on a day, not at midnight.
    private static func due(_ parts: DateComponents?) -> ReminderItem.Due? {
        guard let parts, let year = parts.year, let month = parts.month, let day = parts.day else { return nil }
        guard let hour = parts.hour else { return LocalDay(year: year, month: month, day: day).map(ReminderItem.Due.day) }
        var calendar = gregorian
        // Without a time zone it is due at this time wherever the phone is.
        if let zone = parts.timeZone { calendar.timeZone = zone }
        let time = DateComponents(year: year, month: month, day: day, hour: hour, minute: parts.minute ?? 0)
        return calendar.date(from: time).map(ReminderItem.Due.time)
    }

    private static func parts(of due: ReminderItem.Due) -> DateComponents {
        var parts: DateComponents
        switch due {
        case .day(let day):
            parts = DateComponents(year: day.year, month: day.month, day: day.day)
        case .time(let moment):
            parts = gregorian.dateComponents([.year, .month, .day, .hour, .minute, .second], from: moment)
            parts.timeZone = .current
        }
        parts.calendar = gregorian
        return parts
    }
}

// MARK: - Contacts

private struct PhoneContacts: ContactsPort {
    func find(name: String) async throws -> [ContactCard] {
        try PhoneRefusal.unless(PhonePermissions.contacts, "Contacts")
        let keys: [any CNKeyDescriptor] = [
            CNContactFormatter.descriptorForRequiredKeys(for: .fullName),
            CNContactOrganizationNameKey as CNKeyDescriptor,
            CNContactPhoneNumbersKey as CNKeyDescriptor,
            CNContactEmailAddressesKey as CNKeyDescriptor,
        ]
        let found = try PhoneRefusal.explaining {
            try CNContactStore().unifiedContacts(matching: CNContact.predicateForContacts(matchingName: name), keysToFetch: keys)
        }
        return found.map { contact in
            ContactCard(
                name: CNContactFormatter.string(from: contact, style: .fullName) ?? contact.organizationName,
                organization: contact.organizationName.isEmpty ? nil : contact.organizationName,
                phones: contact.phoneNumbers.map { .init(Self.words($0.label), $0.value.stringValue) },
                mails: contact.emailAddresses.map { .init(Self.words($0.label), $0.value as String) }
            )
        }
    }

    /// "mobile", in the phone's language.
    private static func words(_ label: String?) -> String {
        label.map { CNLabeledValue<NSString>.localizedString(forLabel: $0) } ?? ""
    }
}

// MARK: - Alarms

/// Jarvis's own alarms and timers, which iOS rings and shows like those of Clock.
private struct PhoneAlarms: AlarmsPort {
    private typealias Configuration = AlarmManager.AlarmConfiguration<JarvisTimer>

    private static let weekdays: [Locale.Weekday] = [.sunday, .monday, .tuesday, .wednesday, .thursday, .friday, .saturday]

    /// The extension that draws a countdown is part of this installation. Some ways of installing
    /// leave extensions out, and without it iOS may drop a timer that has a countdown before it
    /// rings: such a timer is then an alarm at the moment it ends.
    private static let drawsCountdowns: Bool = {
        guard let folder = Bundle.main.builtInPlugInsURL else { return false }
        return FileManager.default.fileExists(atPath: folder.appendingPathComponent("JarvisActivity.appex").path)
    }()

    func schedule(id: UUID, title: String, when: AlarmWhen) async throws {
        try PhoneRefusal.unless(PhonePermissions.alarms, "alarms")
        do {
            _ = try await AlarmManager.shared.schedule(id: id, configuration: Self.configuration(title, when))
        } catch AlarmManager.AlarmError.maximumLimitReached {
            throw PhoneRefusal("iOS takes no more alarms from Jarvis; cancel one first")
        } catch {
            throw PhoneRefusal(error.localizedDescription)
        }
    }

    private static func configuration(_ title: String, _ when: AlarmWhen) -> Configuration {
        let schedule: Alarm.Schedule
        switch when {
        case .after(let seconds) where drawsCountdowns:
            // No pause: Jarvis says when it rings, and that has to stay true.
            let presentation = AlarmPresentation(alert: alert(title), countdown: AlarmPresentation.Countdown(title: "Jarvis timer"))
            return .timer(duration: TimeInterval(seconds), attributes: attributes(presentation), stopIntent: nil, secondaryIntent: nil, sound: .default)
        case .after(let seconds):
            schedule = .fixed(Date(timeIntervalSinceNow: TimeInterval(seconds)))
        case .once(let moment):
            schedule = .fixed(moment)
        case .next(let hour, let minute):
            schedule = .relative(.init(time: .init(hour: hour, minute: minute), repeats: .never))
        case .weekly(let hour, let minute, let days):
            schedule = .relative(.init(time: .init(hour: hour, minute: minute), repeats: .weekly(days.sorted().map { weekdays[$0] })))
        }
        return .alarm(schedule: schedule, attributes: attributes(AlarmPresentation(alert: alert(title))), stopIntent: nil, secondaryIntent: nil, sound: .default)
    }

    private static func attributes(_ presentation: AlarmPresentation) -> AlarmAttributes<JarvisTimer> {
        AlarmAttributes(presentation: presentation, metadata: JarvisTimer(), tintColor: .orange)
    }

    /// The title and a stop button; from iOS 26.1 on the button is iOS's own.
    private static func alert(_ title: String) -> AlarmPresentation.Alert {
        let title = LocalizedStringResource(stringLiteral: title)
        if #available(iOS 26.1, *) { return AlarmPresentation.Alert(title: title) }
        return AlarmPresentation.Alert(title: title, stopButton: AlarmButton(text: "Stop", textColor: .white, systemImageName: "stop.fill"))
    }

    func cancel(id: UUID) async throws {
        try PhoneRefusal.explaining { try AlarmManager.shared.cancel(id: id) }
    }

    func scheduled() async throws -> Set<UUID> {
        try PhoneRefusal.explaining { Set(try AlarmManager.shared.alarms.map(\.id)) }
    }
}

// MARK: - Music

/// The owner's music library, and the Music app's player.
private struct PhoneMusic: MusicPort {
    /// How the library names one kind.
    private struct Shelf {
        var query: MPMediaQuery
        var name: String
        var artist: String?
        var id: String
    }

    private static func shelf(_ kind: MusicKind) -> Shelf {
        switch kind {
        case .song:
            Shelf(query: .songs(), name: MPMediaItemPropertyTitle, artist: MPMediaItemPropertyArtist, id: MPMediaItemPropertyPersistentID)
        case .album:
            Shelf(query: .albums(), name: MPMediaItemPropertyAlbumTitle, artist: MPMediaItemPropertyAlbumArtist, id: MPMediaItemPropertyAlbumPersistentID)
        case .artist:
            Shelf(query: .artists(), name: MPMediaItemPropertyArtist, id: MPMediaItemPropertyArtistPersistentID)
        case .playlist:
            Shelf(query: .playlists(), name: MPMediaPlaylistPropertyName, id: MPMediaPlaylistPropertyPersistentID)
        }
    }

    /// (Not on the main thread: reading a large library takes a moment.)
    func items(_ kind: MusicKind, containing word: String?) async throws -> [MusicItem] {
        try PhoneRefusal.unless(PhonePermissions.music, "the music library")
        guard let word else { return Self.entries(kind, Self.shelf(kind).query) }
        let shelf = Self.shelf(kind)
        // A query is an "and" of its conditions: one for the name, one for the artist.
        return [shelf.name, shelf.artist].compactMap(\.self).flatMap { property in
            let query = Self.shelf(kind).query
            query.addFilterPredicate(MPMediaPropertyPredicate(value: word, forProperty: property, comparisonType: .contains))
            return Self.entries(kind, query)
        }
    }

    private static func entries(_ kind: MusicKind, _ query: MPMediaQuery) -> [MusicItem] {
        func entry(_ id: MPMediaEntityPersistentID, _ name: String?, _ artist: String?) -> MusicItem? {
            name.map { MusicItem(id: String(id), kind: kind, name: $0, artist: artist) }
        }
        switch kind {
        case .song:
            return (query.items ?? []).compactMap { entry($0.persistentID, $0.title, $0.artist) }
        case .album:
            return (query.collections ?? []).compactMap(\.representativeItem)
                .compactMap { entry($0.albumPersistentID, $0.albumTitle, $0.albumArtist ?? $0.artist) }
        case .artist:
            return (query.collections ?? []).compactMap(\.representativeItem).compactMap { entry($0.artistPersistentID, $0.artist, nil) }
        case .playlist:
            return (query.collections ?? []).compactMap { $0 as? MPMediaPlaylist }.compactMap { entry($0.persistentID, $0.name, nil) }
        }
    }

    // Apple: "Only use a music player on the app's main thread." The notifications are switched on
    // for the time of a change because only then does the player follow the Music app's state.

    @MainActor
    func play(_ item: MusicItem, shuffled: Bool) async throws {
        try PhoneRefusal.unless(PhonePermissions.music, "the music library")
        let shelf = Self.shelf(item.kind)
        let id = MPMediaEntityPersistentID(item.id)
        shelf.query.addFilterPredicate(MPMediaPropertyPredicate(value: id, forProperty: shelf.id))
        guard id != nil, shelf.query.items?.isEmpty == false else { throw PhoneRefusal("it is not in the music library any more") }
        let player = MPMusicPlayerController.systemMusicPlayer
        player.beginGeneratingPlaybackNotifications()
        defer { player.endGeneratingPlaybackNotifications() }
        player.setQueue(with: shelf.query)
        player.shuffleMode = shuffled ? .songs : .off
        player.play()
        guard await Self.soon({ player.playbackState == .playing }) else {
            throw PhoneRefusal("the Music app was told to play it and has not started")
        }
    }

    @MainActor
    func control(_ action: MusicAction) async throws {
        try PhoneRefusal.unless(PhonePermissions.music, "the music library")
        let player = MPMusicPlayerController.systemMusicPlayer
        player.beginGeneratingPlaybackNotifications()
        defer { player.endGeneratingPlaybackNotifications() }
        let before = player.indexOfNowPlayingItem
        switch action {
        case .play: player.play()
        case .pause: player.pause()
        case .next: player.skipToNextItem()
        case .previous: player.skipToPreviousItem()
        }
        // The Music app follows a moment later, and the answer names the song it is at then.
        // (Skipping back within a song's first seconds, or at the end of the queue, changes
        // nothing: then this only waits.)
        _ = await Self.soon {
            switch action {
            case .play: player.playbackState == .playing
            case .pause: player.playbackState != .playing
            case .next, .previous: player.indexOfNowPlayingItem != before
            }
        }
    }

    @MainActor
    func nowPlaying() async throws -> NowPlaying? {
        try PhoneRefusal.unless(PhonePermissions.music, "the music library")
        let player = MPMusicPlayerController.systemMusicPlayer
        let playing = player.playbackState == .playing
        // Something from another phone's library plays without a name.
        guard player.nowPlayingItem != nil || playing else { return nil }
        return NowPlaying(title: player.nowPlayingItem?.title, artist: player.nowPlayingItem?.artist, playing: playing)
    }

    /// Whether `condition` came true within three seconds. The Music app may have to start
    /// first; how long that takes was not measured.
    @MainActor
    private static func soon(_ condition: () -> Bool) async -> Bool {
        for _ in 0..<15 {
            if condition() { return true }
            guard (try? await Task.sleep(for: .milliseconds(200))) != nil else { return false }
        }
        return condition()
    }
}

// MARK: - Location

/// Where the phone is, read once and only when asked. Core Location answers on the thread its
/// manager was made on, so all of this is on the main one.
@MainActor
private final class PlaceReader: NSObject, LocationPort, CLLocationManagerDelegate {
    private lazy var manager: CLLocationManager = {
        let manager = CLLocationManager()
        manager.delegate = self
        // A street and a house number, as far as iOS can tell quickly.
        manager.desiredAccuracy = kCLLocationAccuracyNearestTenMeters
        return manager
    }()
    private var asked: [CheckedContinuation<Void, Never>] = []
    private var waiting: [CheckedContinuation<CLLocation, any Error>] = []

    /// "Allow Once" reads as not asked again as soon as Jarvis was not in use for a while.
    var permission: ConnectionPermission {
        switch manager.authorizationStatus {
        case .notDetermined: .notAsked
        case .restricted: .restricted
        // Also when Location Services are off for the whole phone.
        case .denied: .denied
        case .authorizedWhenInUse, .authorizedAlways: .allowed
        @unknown default: .denied
        }
    }

    func ask() async {
        guard manager.authorizationStatus == .notDetermined else { return }
        await withCheckedContinuation { (answered: CheckedContinuation<Void, Never>) in
            asked.append(answered)
            manager.requestWhenInUseAuthorization()
        }
    }

    func current() async throws -> PhonePlace {
        try PhoneRefusal.unless(permission, "the location")
        guard UIApplication.shared.applicationState != .background else {
            throw PhoneRefusal("iOS tells Jarvis where the phone is only while Jarvis is in front, and another app is now")
        }
        let location = try await withCheckedThrowingContinuation { (read: CheckedContinuation<CLLocation, any Error>) in
            waiting.append(read)
            manager.requestLocation()
        }
        return PhonePlace(name: await Self.name(of: location), latitude: location.coordinate.latitude,
                          longitude: location.coordinate.longitude, accuracy: location.horizontalAccuracy)
    }

    /// The address, from Apple's map service (the position goes there); `nil` without a network.
    private static func name(of location: CLLocation) async -> String? {
        guard let request = MKReverseGeocodingRequest(location: location) else { return nil }
        // A tool has 30 seconds in all: without a name in time the place is still known.
        let limit = Task {
            try await Task.sleep(for: .seconds(10))
            request.cancel()
        }
        defer { limit.cancel() }
        let address = try? await request.mapItems.first?.address?.fullAddress
        return address?.split(whereSeparator: \.isNewline).joined(separator: ", ")
    }

    private func finish(_ result: Result<CLLocation, any Error>) {
        let waited = waiting
        waiting = []
        for continuation in waited { continuation.resume(with: result) }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let last = locations.last else { return }
        MainActor.assumeIsolated { finish(.success(last)) }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: any Error) {
        let refusal = PhoneRefusal("iOS could not tell where the phone is (\(error.localizedDescription))")
        MainActor.assumeIsolated { finish(.failure(refusal)) }
    }

    nonisolated func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        // iOS calls this once for every new manager too, before the owner has chosen.
        guard manager.authorizationStatus != .notDetermined else { return }
        MainActor.assumeIsolated {
            let all = asked
            asked = []
            for continuation in all { continuation.resume() }
        }
    }
}

// MARK: - Device and links

private struct PhoneDevice: DevicePort {
    @MainActor
    func state() async -> DeviceState {
        var state = await battery()
        // The free space Settings speaks of: with what iOS can clear when it is needed.
        let storage = try? URL(fileURLWithPath: NSHomeDirectory())
            .resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey, .volumeTotalCapacityKey])
        state.freeBytes = storage?.volumeAvailableCapacityForImportantUsage
        state.totalBytes = storage?.volumeTotalCapacity.map(Int64.init)
        return state
    }

    @MainActor
    func battery() async -> DeviceState {
        let device = UIDevice.current
        // iOS answers only while it watches the battery; afterwards it is as it was.
        let watched = device.isBatteryMonitoringEnabled
        device.isBatteryMonitoringEnabled = true
        defer { device.isBatteryMonitoringEnabled = watched }
        let power: DeviceState.Power = switch device.batteryState {
        case .charging: .charging
        case .full: .full
        case .unplugged: .battery
        case .unknown: .unknown
        @unknown default: .unknown
        }
        return DeviceState(
            // -1 when iOS does not know.
            batteryPercent: device.batteryLevel < 0 ? nil : Int((device.batteryLevel * 100).rounded()),
            power: power, lowPowerMode: ProcessInfo.processInfo.isLowPowerModeEnabled, freeBytes: nil, totalBytes: nil
        )
    }
}

/// Opens a link as the app itself. iOS allows that only while Jarvis is in front.
private struct AppLinkOpener: LinkOpener {
    @MainActor
    func open(_ url: URL) async -> LinkOpening {
        guard UIApplication.shared.applicationState == .active else {
            return .refused("iOS lets Jarvis open another app only while Jarvis is in front")
        }
        return await UIApplication.shared.open(url) ? .opened : .refused("iOS found no app for it")
    }
}
