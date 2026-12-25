import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

// The runner's read of an app in requests that each have a bound (`BoundedReader`), against an
// app that answers them as XCTest's accessibility client does. Time passes only when the app is
// asked something.

/// An app on the screen.
private final class AskedApp {
    struct Element {
        var fields: RawElement
        var children: [Int] = []
    }

    /// One element of an answer, with as much below it as the request allowed.
    struct Answer {
        let element: Int
        let children: [Answer]
    }

    struct Question: Equatable {
        var element: Int
        var levels: Int
        var children: Int
    }

    private(set) var elements: [Element] = []
    private(set) var asked: [Question] = []
    /// A request for more levels fails when more are there. On a real iPhone this moves between
    /// 56 and 64.
    var ceiling = 62
    /// What happens instead of an answer: called with the question and how many came before it.
    var trouble: (Question, Int) -> TreeRequestFailure? = { _, _ in nil }
    /// Whether the system says which cells of a list are on the screen.
    var namesCells = true
    var nowMs: UInt64 = 0
    var costMs: UInt64 = 10

    static let screen = Rect(x: 0, y: 0, width: 400, height: 800)

    init() {
        add(XCUIElementTypeCode.application, "App", Self.screen, under: nil)
    }

    @discardableResult
    func add(_ type: UInt, _ label: String, _ frame: Rect = screen, under parent: Int?) -> Int {
        let id = elements.count
        elements.append(Element(fields: RawElement(elementType: type, label: label, identifier: "e\(id)", frame: frame, hasFocus: false)))
        if let parent { elements[parent].children.append(id) }
        return id
    }

    /// `count` elements, each inside the one before it. The last one.
    @discardableResult
    func nest(_ count: Int, under parent: Int = 0) -> Int {
        var last = parent
        for _ in 0..<count { last = add(XCUIElementTypeCode.other, "", under: last) }
        return last
    }

    /// `count` rows of 40 points, each with its text, the first one `scrolled` points above the
    /// top of the screen.
    func rows(_ count: Int, _ type: UInt = XCUIElementTypeCode.cell, scrolled: Double = 0, under list: Int) {
        for i in 0..<count {
            let frame = Rect(x: 0, y: Double(i) * 40 - scrolled, width: 400, height: 40)
            let row = add(type, "", frame, under: list)
            add(XCUIElementTypeCode.staticText, "Row \(i)", frame, under: row)
        }
    }

    /// The whole screen as it is.
    func whole(_ id: Int = 0) -> RawElement {
        var e = elements[id].fields
        e.children = elements[id].children.map { whole($0) }
        return e
    }

    private func depth(_ id: Int) -> Int { 1 + (elements[id].children.map(depth).max() ?? 0) }

    private func answer(_ id: Int, _ levels: Int, _ children: Int) -> Answer {
        Answer(element: id, children: levels <= 1 ? [] : elements[id].children.prefix(children).map { answer($0, levels - 1, children) })
    }

    var source: TreeSource<Int, Answer> {
        TreeSource(
            tree: { [self] place, levels, children in
                let question = Question(element: place, levels: levels, children: children)
                let before = asked.count
                asked.append(question)
                nowMs += costMs
                if let failure = trouble(question, before) { throw failure }
                if levels > ceiling, depth(place) > ceiling { throw TreeRequestFailure.tooDeep }
                return answer(place, levels, children)
            },
            place: { $0.element },
            children: { $0.children },
            fields: { [self] in elements[$0.element].fields },
            cellsOnScreen: { [self] list in
                guard namesCells else { return nil }
                nowMs += costMs
                return elements[list].children.filter {
                    let e = elements[$0].fields
                    return e.elementType == XCUIElementTypeCode.cell && e.frame.y < Self.screen.height && e.frame.y + e.frame.height > 0
                }
            }
        )
    }

    func read(_ reader: inout BoundedReader) throws -> BoundedReader.Reading {
        try reader.read("app", at: 0, from: source, clock: { [self] in nowMs })
    }
}

/// Labels of all elements with one, in the tree's order.
private func labels(_ e: RawElement) -> [String] {
    (e.label.isEmpty ? [] : [e.label]) + e.children.flatMap { labels($0) }
}

private func cuts(_ e: RawElement) -> Int {
    (e.childrenCut ? 1 : 0) + e.children.map { cuts($0) }.reduce(0, +)
}

@Suite("Reading an app in requests with a bound")
struct BoundedReaderTests {
    private let app = AskedApp()
    private var reader = BoundedReader()

    @Test("an ordinary screen costs one request and comes back whole")
    mutating func ordinary() throws {
        let page = app.nest(10)
        app.rows(20, under: page)
        let reading = try app.read(&reader)
        #expect(reading.root == app.whole())
        #expect(app.asked == [.init(element: 0, levels: 56, children: 50)])
    }

    // MARK: - Nested deep

    @Test("a page nested deeper than one request may go is read on from where it was cut",
          arguments: [57, 60, 63, 85, 120, 150])
    mutating func deep(_ levels: Int) throws {
        let last = app.nest(levels - 2)
        app.add(XCUIElementTypeCode.button, "Pay", under: last)
        let reading = try app.read(&reader)
        #expect(reading.root == app.whole())
        #expect(cuts(reading.root) == 0)
        #expect(app.asked.allSatisfy { $0.levels == 56 })
    }

    @Test("an element on the last level with nothing under it costs a request and is not cut")
    mutating func lastLevel() throws {
        let last = app.nest(54)
        app.add(XCUIElementTypeCode.button, "Pay", under: last)
        let reading = try app.read(&reader)
        #expect(reading.root == app.whole())
        #expect(app.asked.count == 2)
    }

    @Test("an app that refuses so many levels is asked for fewer, and next time for those at once")
    mutating func refuses() throws {
        app.ceiling = 30
        app.add(XCUIElementTypeCode.button, "Pay", under: app.nest(70))
        #expect(try app.read(&reader).root == app.whole())
        #expect(app.asked.prefix(3).map(\.levels) == [56, 40, 24])
        #expect(app.asked.dropFirst(3).allSatisfy { $0.levels == 24 })
        let before = app.asked.count
        #expect(try app.read(&reader).root == app.whole())
        #expect(app.asked[before].levels == 24)
    }

    @Test("an app that refuses every number of levels fails, and nothing is learned from it")
    mutating func refusesAll() throws {
        app.trouble = { question, _ in question.element == 0 ? .tooDeep : nil }
        #expect(throws: TreeRequestFailure.tooDeep) { try app.read(&reader) }
        #expect(app.asked.map(\.levels) == [56, 40, 24, 12])
        app.trouble = { _, _ in nil }
        #expect(try app.read(&reader).root == app.whole())
        #expect(app.asked.last?.levels == 56)
    }

    @Test("past the depth the core reads nothing more is asked, and the tree says it is cut")
    mutating func bottomless() throws {
        app.nest(300)
        let reading = try app.read(&reader)
        #expect(app.asked.count == 3)
        #expect(cuts(reading.root) == 1)
        #expect(UiTreeBuilder.build(reading.root, screenSize: nil).treeCut)
    }

    // MARK: - An app that hangs

    @Test("an app that does not answer is asked once: no fewer levels, no second try")
    mutating func hangs() throws {
        app.trouble = { _, _ in .noAnswer }
        #expect(throws: TreeRequestFailure.noAnswer) { try app.read(&reader) }
        #expect(app.asked.count == 1)
    }

    @Test("it stops answering after the first request: what is there comes back, cut, and nobody asks again")
    mutating func hangsLater() throws {
        let last = app.nest(54)
        for name in ["One", "Two", "Three"] { app.add(XCUIElementTypeCode.button, name, under: last) }
        app.trouble = { _, before in before == 0 ? nil : .noAnswer }
        let reading = try app.read(&reader)
        #expect(app.asked.count == 2)
        #expect(cuts(reading.root) == 3)
        #expect(labels(reading.root) == ["App", "One", "Two", "Three"])
    }

    @Test("further requests end after 5 s; what was not read by then is marked")
    mutating func slow() throws {
        let last = app.nest(54)
        for i in 0..<40 { app.add(XCUIElementTypeCode.button, "B\(i)", under: last) }
        app.costMs = 400
        let reading = try app.read(&reader)
        #expect(app.nowMs <= 5_400)
        #expect(cuts(reading.root) == 40 - (app.asked.count - 1))
        #expect(cuts(reading.root) > 0)
    }

    @Test("no more than 100 further requests, however fast they come back")
    mutating func manyRequests() throws {
        let last = app.nest(53)
        for part in 0..<4 {
            let box = app.add(XCUIElementTypeCode.other, "", under: last)
            for i in 0..<40 { app.add(XCUIElementTypeCode.button, "B\(part) \(i)", under: box) }
        }
        let reading = try app.read(&reader)
        #expect(reading.requests == 101)
        #expect(cuts(reading.root) == 60)
    }

    @Test("a part that was read again with more children: nobody asks about the old one")
    mutating func replaced() throws {
        let list = app.add(XCUIElementTypeCode.table, "List", under: app.nest(52))
        app.rows(60, under: list)
        let reading = try app.read(&reader)
        #expect(reading.root == app.whole())
        // The list with more rows, and nothing for the 50 texts on the last level before.
        #expect(app.asked.count == 2)
    }

    @Test("what is on the screen is read before what is not")
    mutating func seenFirst() throws {
        let last = app.nest(53)
        let above = app.add(XCUIElementTypeCode.other, "Above", Rect(x: 0, y: -900, width: 400, height: 800), under: last)
        let seen = app.add(XCUIElementTypeCode.other, "Seen", under: last)
        _ = app.add(XCUIElementTypeCode.button, "Old", Rect(x: 0, y: -900, width: 400, height: 40), under: above)
        let pay = app.add(XCUIElementTypeCode.button, "Pay", Rect(x: 0, y: 100, width: 400, height: 40), under: seen)
        app.add(XCUIElementTypeCode.staticText, "Pay now", Rect(x: 0, y: 100, width: 400, height: 40), under: pay)
        _ = try app.read(&reader)
        #expect(app.asked.dropFirst().first?.element == pay)
    }

    // MARK: - Many children

    @Test("more rows than one request brings: the list is asked for again with more")
    mutating func rows() throws {
        let list = app.add(XCUIElementTypeCode.table, "List", under: app.nest(3))
        app.rows(120, under: list)
        let reading = try app.read(&reader)
        #expect(reading.root == app.whole())
        #expect(app.asked == [.init(element: 0, levels: 56, children: 50), .init(element: list, levels: 56, children: 200)])
    }

    @Test("a list of a thousand rows scrolled to its middle: the rows on the screen are there, and it is not cut")
    mutating func longList() throws {
        let list = app.add(XCUIElementTypeCode.table, "List", under: app.nest(3))
        app.rows(1_000, scrolled: 20_010, under: list)
        for turn in 1...2 {
            let before = app.asked.count
            let reading = try app.read(&reader)
            let seen = labels(reading.root)
            for i in 501...519 { #expect(seen.filter { $0 == "Row \(i)" }.count == 1, "row \(i), turn \(turn)") }
            #expect(cuts(reading.root) == 0)
            // The second time it is known that the list is long: its first 200 rows are not read.
            #expect(app.asked[before...].contains { $0.children == 200 && $0.element == list } == (turn == 1))
        }
    }

    @Test("the cells on the screen are among the first rows: none comes twice")
    mutating func longListAtItsTop() throws {
        let list = app.add(XCUIElementTypeCode.table, "List", under: app.nest(3))
        app.rows(1_000, under: list)
        _ = try app.read(&reader)
        let seen = labels(try app.read(&reader).root)
        #expect(Set(seen).count == seen.count)
        #expect(seen.contains("Row 0") && seen.contains("Row 19"))
    }

    @Test("a list whose cells on the screen do not cover it is marked as cut")
    mutating func gapInTheList() throws {
        let list = app.add(XCUIElementTypeCode.table, "List", under: app.nest(3))
        app.rows(1_000, XCUIElementTypeCode.other, scrolled: 20_010, under: list)
        let frame = Rect(x: 0, y: 10, width: 400, height: 40)
        app.add(XCUIElementTypeCode.staticText, "Alone", frame, under: app.add(XCUIElementTypeCode.cell, "", frame, under: list))
        let reading = try app.read(&reader)
        #expect(cuts(reading.root) == 1)
        #expect(labels(reading.root).contains("Alone"))
    }

    @Test("a long page that is no list is read with all its parts")
    mutating func longPage() throws {
        let page = app.add(XCUIElementTypeCode.webView, "Page", under: app.nest(3))
        for i in 0..<900 { app.add(XCUIElementTypeCode.staticText, "Line \(i)", under: page) }
        let reading = try app.read(&reader)
        #expect(reading.root == app.whole())
        #expect(app.asked.map(\.children) == [50, 200, 2_000])
    }

    @Test("a page too big to come in time is marked as cut, and is not asked for whole again")
    mutating func tooBig() throws {
        let page = app.add(XCUIElementTypeCode.webView, "Page", under: app.nest(3))
        for i in 0..<900 { app.add(XCUIElementTypeCode.staticText, "Line \(i)", under: page) }
        app.trouble = { question, _ in question.children == 2_000 ? .noAnswer : nil }
        for _ in 1...2 {
            let reading = try app.read(&reader)
            #expect(cuts(reading.root) == 1)
            #expect(labels(reading.root).count == 202)
        }
        #expect(app.asked.map(\.children) == [50, 200, 2_000, 50, 200])
        // It may have been a bad moment: after five minutes it is tried again.
        app.trouble = { _, _ in nil }
        app.nowMs += 300_000
        #expect(try app.read(&reader).root == app.whole())
    }

    @Test("a list whose cells the system does not name is read like a page")
    mutating func cellsUnknown() throws {
        app.namesCells = false
        let list = app.add(XCUIElementTypeCode.table, "List", under: app.nest(3))
        app.rows(1_000, under: list)
        #expect(try app.read(&reader).root == app.whole())
        #expect(app.asked.map(\.children) == [50, 200, 2_000])
    }

    // MARK: - A screen that changes, and answers that say nothing

    @Test("an element that has gone meanwhile: the screen is read again, once")
    mutating func changes() throws {
        app.add(XCUIElementTypeCode.button, "Pay", under: app.nest(60))
        app.trouble = { _, before in before == 1 ? .notThere : nil }
        #expect(try app.read(&reader).root == app.whole())
        app.trouble = { question, _ in question.element == 0 ? nil : .notThere }
        let reading = try app.read(&reader)
        #expect(cuts(reading.root) == 1)
        #expect(app.asked.filter { $0.element == 0 }.count == 4)
    }

    @Test("a further request that fails leaves the rest as it is, marked")
    mutating func partFails() throws {
        let last = app.nest(53)
        for name in ["One", "Two", "Three"] {
            let part = app.add(XCUIElementTypeCode.other, name, under: last)
            app.add(XCUIElementTypeCode.button, name + " button", under: app.nest(4, under: part))
        }
        app.trouble = { _, before in before == 2 ? .other("XCTDaemonErrorDomain 13") : nil }
        let reading = try app.read(&reader)
        #expect(cuts(reading.root) == 1)
        #expect(labels(reading.root).filter { $0.hasSuffix("button") }.count == 2)
    }

    @Test("an answer without one frame, or without its application, is no answer")
    mutating func saysNothing() throws {
        let bare = AskedApp()
        bare.add(XCUIElementTypeCode.button, "", Rect(x: 0, y: 0, width: 0, height: 0), under: 0)
        let empty = TreeSource<Int, AskedApp.Answer>(
            tree: bare.source.tree, place: bare.source.place, children: bare.source.children,
            fields: { _ in RawElement(elementType: XCUIElementTypeCode.application, frame: Rect(x: 0, y: 0, width: 0, height: 0)) },
            cellsOnScreen: { _ in nil }
        )
        #expect(throws: TreeRequestFailure.empty) { try reader.read("app", at: 0, from: empty, clock: { 0 }) }
        let untyped = TreeSource<Int, AskedApp.Answer>(
            tree: bare.source.tree, place: bare.source.place, children: bare.source.children,
            fields: { _ in RawElement(elementType: 0, frame: AskedApp.screen) }, cellsOnScreen: { _ in nil }
        )
        #expect(throws: TreeRequestFailure.empty) { try reader.read("app", at: 0, from: untyped, clock: { 0 }) }
    }

    // MARK: - Any screen

    @Test("any tree, any ceiling, any trouble: what is missing lies under an element marked as cut",
          arguments: 0..<60)
    mutating func anyTree(_ seed: Int) throws {
        var dice = SeededNumbers(UInt64(seed))
        app.ceiling = [62, 56, 41, 24, 13].randomElement(using: &dice)!
        var parents = [app.nest(Int.random(in: 0...70, using: &dice))]
        for _ in 0..<Int.random(in: 1...60, using: &dice) {
            let parent = parents.randomElement(using: &dice)!
            switch Int.random(in: 0..<5, using: &dice) {
            case 0: parents.append(app.nest(Int.random(in: 1...40, using: &dice), under: parent))
            case 1:
                let kind = [XCUIElementTypeCode.table, XCUIElementTypeCode.collectionView, XCUIElementTypeCode.other].randomElement(using: &dice)!
                let list = app.add(kind, "", under: parent)
                app.rows([3, 49, 50, 51, 200, 260].randomElement(using: &dice)!, scrolled: Double(Int.random(in: 0...3_000, using: &dice)), under: list)
            default: parents.append(app.add(XCUIElementTypeCode.other, "x", under: parent))
            }
        }
        let troubled = seed % 3 == 0
        var luck = SeededNumbers(UInt64(seed) &+ 1_000)
        app.trouble = { question, _ in
            guard troubled, question.element != 0, Int.random(in: 0..<6, using: &luck) == 0 else { return nil }
            return [TreeRequestFailure.other("x"), .noAnswer].randomElement(using: &luck)
        }
        app.namesCells = seed % 2 == 0
        let reading = try app.read(&reader)
        compare(reading.root, 0, level: 1)
        #expect(app.nowMs < 6_000)

        /// Everything under element `id` is in `read`, unless `read` says that something is
        /// missing or the element is a list of more than 200 rows and the missing one is off
        /// the screen.
        func compare(_ read: RawElement, _ id: Int, level: Int) {
            let element = app.elements[id]
            #expect(read.identifier == element.fields.identifier)
            if read.childrenCut { return }
            let found = Dictionary(read.children.map { ($0.identifier, $0) }, uniquingKeysWith: { a, _ in
                Issue.record("\(a.identifier) comes twice (seed \(seed))")
                return a
            })
            #expect(found.count == read.children.count)
            for child in element.children {
                let there = app.elements[child].fields
                if let part = found[there.identifier] {
                    compare(part, child, level: level + 1)
                } else {
                    let hidden = there.frame.y >= AskedApp.screen.height || there.frame.y + there.frame.height <= 0
                    #expect(hidden && element.children.count >= 200, "\(there.identifier) is missing and nothing says so (seed \(seed), level \(level))")
                }
            }
        }
    }
}

@Suite("Two readings of the same screen compared")
struct ReadingComparisonTests {
    /// One button with every kind of fact in it, and a few plain elements.
    private func screen(_ change: (inout RawElement) -> Void = { _ in }) -> RawElement {
        var button = RawElement(elementType: XCUIElementTypeCode.textField, label: "Name", value: "Ada", identifier: "name", placeholder: "Your name",
                                frame: Rect(x: 0, y: 40, width: 400, height: 40), isEnabled: false, isSelected: true, hasFocus: false)
        change(&button)
        let zero = Rect(x: 0, y: 0, width: 0, height: 0)
        return RawElement(elementType: XCUIElementTypeCode.other, frame: zero,
                          children: [button] + (0..<3).map { _ in RawElement(elementType: XCUIElementTypeCode.other, frame: zero) })
    }

    @Test("the same screen, and one that tells more: nothing is missing")
    func same() {
        #expect(screen().lacks(screen()).isEmpty)
        #expect(screen().lacks(screen { $0.label = "" }).isEmpty)
    }

    @Test("every kind of fact is missed", arguments: [
        "types", "labels", "values", "identifiers", "placeholders", "frames", "disabled elements", "selected elements", "the focus",
    ])
    func missing(_ kind: String) {
        let less = screen {
            switch kind {
            case "types": $0.elementType = XCUIElementTypeCode.other
            case "labels": $0.label = ""
            case "values": $0.value = nil
            case "identifiers": $0.identifier = ""
            case "placeholders": $0.placeholder = ""
            case "frames": $0.frame = Rect(x: 0, y: 0, width: 0, height: 0)
            case "disabled elements": $0.isEnabled = true
            case "selected elements": $0.isSelected = false
            default: $0.hasFocus = nil
            }
        }
        #expect(less.lacks(screen()) == [kind])
    }

    @Test("a clock that went on is no difference; a tree of less than half the elements is")
    func fewer() {
        #expect(screen { $0.value = "Grace" }.lacks(screen()).isEmpty)
        var few = screen()
        few.children = [few.children[0]]
        var many = screen()
        many.children += many.children
        #expect(few.lacks(many) == ["half of the elements"])
        #expect(many.lacks(few).isEmpty)
    }
}

@Suite("What XCTest says when a request for a tree fails")
struct TreeRequestFailureTests {
    @Test("the four cases, from XCTest's own words", arguments: [
        ("Error kAXErrorIllegalArgument getting snapshot for element <AXUIElementRef 0x28>", TreeRequestFailure.tooDeep),
        ("Error kAXErrorIPCTimeout getting snapshot for element <AXUIElementRef 0x28>", .noAnswer),
        ("Timed out while evaluating snapshot.", .noAnswer),
        ("Error kAXErrorServerNotFound getting snapshot for element <AXUIElementRef 0x28>", .notThere),
        ("Error kAXErrorCannotComplete getting snapshot for element <AXUIElementRef 0x28>", .notThere),
        ("Error kAXErrorInvalidUIElement getting snapshot for element <AXUIElementRef 0x28>", .notThere),
    ])
    func cases(_ text: String, _ failure: TreeRequestFailure) {
        let error = NSError(domain: "com.apple.dt.xctest.ui-testing.error", code: 10_005, userInfo: [NSLocalizedDescriptionKey: text])
        #expect(TreeRequestFailure(error) == failure)
    }

    @Test("anything else keeps its number, never its words: they can quote the screen")
    func others() {
        let error = NSError(domain: "XCTDaemonErrorDomain", code: 41, userInfo: [NSLocalizedDescriptionKey: "no match for \"Balance 1,234\""])
        let failure = TreeRequestFailure(error)
        #expect(failure == .other("XCTDaemonErrorDomain 41"))
        #expect(!String(describing: failure).contains("Balance"))
    }
}
