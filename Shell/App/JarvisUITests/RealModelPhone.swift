import Contacts
import EventKit
import UIKit
import XCTest
import JarvisKit

/// What iOS holds, read with Apple's own frameworks from the test process: the judge of the
/// real-model tasks. Nothing here goes through Jarvis, and nothing here is what a model said.
///
/// `scripts/real-model-qa.sh` lets the test process (not Jarvis) read and write the contacts,
/// the calendars and the reminders of the simulator.
enum PhoneFacts {
    struct NotReadable: Error, CustomStringConvertible {
        var description: String
    }

    // MARK: Contacts

    struct Person: Equatable, CustomStringConvertible {
        var given: String
        var family: String
        var phones: [String] = []
        var emails: [String] = []

        var name: String { [given, family].filter { !$0.isEmpty }.joined(separator: " ") }
        var description: String {
            "\(name) (\((phones + emails).joined(separator: ", ")))"
        }
    }

    private static var personKeys: [any CNKeyDescriptor] {
        [CNContactGivenNameKey, CNContactFamilyNameKey, CNContactPhoneNumbersKey, CNContactEmailAddressesKey] as [any CNKeyDescriptor]
    }

    private static func contactStore() throws -> CNContactStore {
        let status = CNContactStore.authorizationStatus(for: .contacts)
        guard status == .authorized else {
            throw NotReadable(description: "the test process may not read the contacts (status \(status.rawValue)); real-model-qa.sh grants it")
        }
        return CNContactStore()
    }

    /// Everyone in the contacts, by name.
    static func people() throws -> [Person] {
        var people: [Person] = []
        try contactStore().enumerateContacts(with: CNContactFetchRequest(keysToFetch: personKeys)) { contact, _ in
            people.append(Person(given: contact.givenName, family: contact.familyName,
                                 phones: contact.phoneNumbers.map(\.value.stringValue),
                                 emails: contact.emailAddresses.map { $0.value as String }))
        }
        return people.sorted { $0.description < $1.description }
    }

    static func add(_ person: Person) throws {
        let contact = CNMutableContact()
        contact.givenName = person.given
        contact.familyName = person.family
        contact.phoneNumbers = person.phones.map {
            CNLabeledValue(label: CNLabelPhoneNumberMobile, value: CNPhoneNumber(stringValue: $0))
        }
        contact.emailAddresses = person.emails.map { CNLabeledValue(label: CNLabelHome, value: $0 as NSString) }
        let request = CNSaveRequest()
        request.add(contact, toContainerWithIdentifier: nil)
        try contactStore().execute(request)
    }

    static func removePeople(where unwanted: (Person) -> Bool) throws {
        let store = try contactStore()
        var found: [CNMutableContact] = []
        try store.enumerateContacts(with: CNContactFetchRequest(keysToFetch: personKeys)) { contact, _ in
            let person = Person(given: contact.givenName, family: contact.familyName)
            if unwanted(person), let copy = contact.mutableCopy() as? CNMutableContact { found.append(copy) }
        }
        guard !found.isEmpty else { return }
        let request = CNSaveRequest()
        for contact in found { request.delete(contact) }
        try store.execute(request)
    }

    /// The contacts exactly as a task should find them: `person` once, nobody else of that name.
    static func reset(_ person: Person, alsoRemoving names: [String] = []) throws {
        try removePeople { $0.name == person.name || names.contains($0.name) }
        try add(person)
    }

    // MARK: Calendar and reminders

    struct Event: Equatable, CustomStringConvertible {
        var title: String
        var start: Date
        var end: Date
        var allDay: Bool

        var description: String {
            let time = DateFormatter()
            time.locale = Locale(identifier: "en_US_POSIX")
            time.dateFormat = "EEE d MMM HH:mm"
            return "\"\(title)\" \(time.string(from: start)) to \(time.string(from: end))\(allDay ? ", all day" : "")"
        }
    }

    private static func eventStore(_ kind: EKEntityType) throws -> EKEventStore {
        let status = EKEventStore.authorizationStatus(for: kind)
        guard status == .fullAccess else {
            throw NotReadable(description: "the test process may not read the \(kind == .event ? "calendar" : "reminders") (status \(status.rawValue)); real-model-qa.sh grants it")
        }
        return EKEventStore()
    }

    private static func find(_ title: String, in store: EKEventStore) -> [EKEvent] {
        let day: TimeInterval = 24 * 60 * 60
        // EventKit searches at most four years at once; tasks are about the coming days.
        let range = store.predicateForEvents(withStart: Date(timeIntervalSinceNow: -60 * day),
                                             end: Date(timeIntervalSinceNow: 400 * day), calendars: nil)
        return store.events(matching: range).filter { ($0.title ?? "").localizedCaseInsensitiveContains(title) }
    }

    /// Events whose title holds `title`, from two months back to a year ahead.
    static func events(titled title: String) throws -> [Event] {
        find(title, in: try eventStore(.event)).map {
            Event(title: $0.title ?? "", start: $0.startDate, end: $0.endDate, allDay: $0.isAllDay)
        }
    }

    static func removeEvents(titled title: String) throws {
        let store = try eventStore(.event)
        for event in find(title, in: store) { try store.remove(event, span: .futureEvents, commit: false) }
        try store.commit()
    }

    private static func reminderItems(_ store: EKEventStore) async -> [EKReminder] {
        await withCheckedContinuation { done in
            store.fetchReminders(matching: store.predicateForReminders(in: nil)) { found in
                nonisolated(unsafe) let items = found ?? []
                done.resume(returning: items)
            }
        }
    }

    /// The titles of all reminders that are not done.
    @MainActor
    static func openReminders() async throws -> [String] {
        await reminderItems(try eventStore(.reminder)).filter { !$0.isCompleted }.map { $0.title ?? "" }.sorted()
    }

    @MainActor
    static func removeReminders(containing text: String) async throws {
        let store = try eventStore(.reminder)
        for item in await reminderItems(store) where (item.title ?? "").localizedCaseInsensitiveContains(text) {
            try store.remove(item, commit: false)
        }
        try store.commit()
    }

    static func addReminder(_ title: String) throws {
        let store = try eventStore(.reminder)
        guard let list = store.defaultCalendarForNewReminders() else {
            throw NotReadable(description: "there is no list for new reminders on this phone")
        }
        let item = EKReminder(eventStore: store)
        item.title = title
        item.calendar = list
        try store.save(item, commit: true)
    }

    /// The names of the reminder lists.
    static func reminderLists() throws -> [String] {
        try eventStore(.reminder).calendars(for: .reminder).map(\.title).sorted()
    }

    static func removeReminderLists(named name: String) throws {
        let store = try eventStore(.reminder)
        for list in store.calendars(for: .reminder) where list.title.localizedCaseInsensitiveContains(name) {
            try store.removeCalendar(list, commit: false)
        }
        try store.commit()
    }

    // MARK: Settings

    /// Waits until `reading` is `wanted` (a preference reaches other processes a moment after
    /// the switch), at most `timeout` seconds; returns the last reading.
    @MainActor
    static func settled(_ wanted: Bool, timeout: TimeInterval = 5, _ reading: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while reading() != wanted, Date() < deadline { try? await Task.sleep(for: .milliseconds(200)) }
        return reading()
    }

    /// The switch `name` in the Settings app, reached by tapping the rows of `path`: read from
    /// Settings itself, for what iOS tells no other app.
    @MainActor
    static func settingsSwitch(_ name: String, path: [String]) throws -> XCUIElement {
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.terminate()
        settings.launch()
        for row in path {
            // The row's text: the row itself is a button on some screens and a cell on others.
            let element = settings.staticTexts[row].firstMatch
            try scroll(settings, to: element, named: row)
            element.tap()
        }
        let element = settings.switches[name].firstMatch
        try scroll(settings, to: element, named: name)
        return element
    }

    @MainActor
    private static func scroll(_ app: XCUIApplication, to element: XCUIElement, named name: String) throws {
        // Settings' longest lists are three to four screens.
        for _ in 0..<8 {
            if element.waitForExistence(timeout: 2), element.isHittable { return }
            app.swipeUp()
        }
        throw NotReadable(description: "Settings shows no \"\(name)\"")
    }

    /// Puts a Settings switch into the state a task starts from.
    @MainActor
    static func setSettingsSwitch(_ name: String, path: [String], on: Bool) throws {
        let element = try settingsSwitch(name, path: path)
        guard (element.value as? String == "1") != on else { return }
        // The row is the switch's element; the switch itself sits at its right end.
        element.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        guard (element.value as? String == "1") == on else {
            throw NotReadable(description: "the switch \"\(name)\" could not be set for the task")
        }
    }

    // MARK: Text

    /// The digits of a phone number or an answer.
    static func digits(_ text: String) -> String { text.filter(\.isASCIIDigit) }
}

private extension Character {
    var isASCIIDigit: Bool { ("0"..."9").contains(self) }
}
