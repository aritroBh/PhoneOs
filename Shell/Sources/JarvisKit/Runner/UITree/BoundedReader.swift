import Foundation
import JarvisCore

/// Why a request for a tree brought nothing, as far as it decides what comes next.
public enum TreeRequestFailure: Error, Sendable, Equatable, CustomStringConvertible {
    /// More levels lie under the element than one request can carry.
    case tooDeep
    /// No answer within the time limit: the app hangs, or has too much to tell.
    case noAnswer
    /// Nobody is there to ask: the app is starting, or the element has gone.
    case notThere
    /// An answer that says nothing: no frame anywhere, or no application.
    case empty
    /// Anything else. Never XCTest's words: they can quote the screen.
    case other(String)

    /// XCTest names the reason in the text of its error only.
    public init(_ error: any Error) {
        let text = String(describing: error)
        let error = error as NSError
        func says(_ names: String...) -> Bool { names.contains { text.contains($0) } }
        if says("kAXErrorIllegalArgument") {
            self = .tooDeep
        } else if says("kAXErrorIPCTimeout", "Timed out", "timed out") {
            self = .noAnswer
        } else if says("kAXErrorServerNotFound", "kAXErrorCannotComplete", "kAXErrorInvalidUIElement") {
            self = .notThere
        } else {
            self = .other("\(error.domain) \(error.code)")
        }
    }

    public var description: String {
        switch self {
        case .tooDeep: "the page is nested too deep to be read"
        case .noAnswer: "the app did not answer in time"
        case .notThere: "the app is not there yet, or has gone"
        case .empty: "the answer had nothing in it"
        case .other(let what): "the screen could not be read (\(what))"
        }
    }
}

/// How an app is asked for its tree. `Place` names an element in a request; `Node` is an element
/// as a request brought it, with what lies under it.
public struct TreeSource<Place, Node> {
    /// The tree under a place: so many levels, the place itself being the first, and so many
    /// children under any element. Throws a `TreeRequestFailure`.
    var tree: (_ place: Place, _ levels: Int, _ children: Int) throws -> Node
    var place: (Node) -> Place?
    var children: (Node) -> [Node]
    /// The element's own fields, without its children.
    var fields: (Node) -> RawElement
    /// The cells of a list that are on the screen; `nil` when the system does not tell.
    var cellsOnScreen: (Place) -> [Place]?

    public init(
        tree: @escaping (_ place: Place, _ levels: Int, _ children: Int) throws -> Node,
        place: @escaping (Node) -> Place?,
        children: @escaping (Node) -> [Node],
        fields: @escaping (Node) -> RawElement,
        cellsOnScreen: @escaping (Place) -> [Place]?
    ) {
        self.tree = tree
        self.place = place
        self.children = children
        self.fields = fields
        self.cellsOnScreen = cellsOnScreen
    }
}

/// Reads an app's tree in several requests that each have a bound, and puts the answers together.
///
/// The public way, `XCUIElement.snapshot()`, asks for everything at once. It knows no time
/// limit, so one app that hangs holds the runner for minutes; and it fails whole on a page
/// nested deeper than about 56 to 64 levels, which many React Native apps have
/// (docs/research/iphone/what-it-means.md, 1.3 and 1.7).
///
/// XCTest does not say where a request was cut. So an element on the last level without children
/// is asked again, and so is one that has as many children as were asked for. What was not read
/// in the end is marked (`RawElement.childrenCut`): the core then asks the owner before it
/// touches the screen.
public struct BoundedReader: Sendable {
    public struct Limits: Sendable, Equatable {
        /// Levels of one request, and what follows when an app refuses so many.
        public var levels = [56, 40, 24, 12]
        /// Children under one element: in the first request, …
        public var children = 50
        /// … for an element that has that many, …
        public var moreChildren = 200
        /// … and for one that has that many as well and is no list. A web page holds all its
        /// text under one element.
        public var allChildren = 2_000
        /// Further requests for one tree.
        public var requests = 100
        /// No further request begins later than this after the first.
        public var time: Duration = .seconds(5)
        /// How long an app is not asked again for as many children as it could not deliver.
        public var memory: Duration = .seconds(300)
        /// A list counts as read when its cells on the screen reach over this share of it.
        public var cover = 0.5

        public init() {}
    }

    public struct Reading: Sendable, Equatable {
        public var root: RawElement
        public var requests: Int
        /// Levels one request could ask for.
        public var levels: Int
    }

    private let limits: Limits
    /// Levels that worked in an app that refused more.
    private var levels: [String: Int] = [:]
    /// Lists with more rows than `moreChildren`: their cells on the screen are read at once.
    private var longLists: Set<String> = []
    /// As many children did not come in time from an app.
    private var tooMany: [String: (children: Int, untilMs: UInt64)] = [:]

    public init(limits: Limits = Limits()) {
        self.limits = limits
    }

    /// The tree of `app` under `root`. Throws a `TreeRequestFailure` when its first request
    /// brought nothing. `clock`: milliseconds that never go back.
    public mutating func read<Place, Node>(
        _ app: String, at root: Place, from source: TreeSource<Place, Node>, clock: () -> UInt64 = RunnerUptimeClock.nowMs
    ) throws -> Reading {
        let untilMs = clock() &+ limits.time.wholeMilliseconds
        var requests = 0
        // A screen that changed while it was read is read again, once.
        return try read(app, root, source, clock, untilMs, &requests, again: true)
            ?? read(app, root, source, clock, untilMs, &requests, again: false)!
    }

    /// An element of the tree that is put together.
    private final class Branch<Node> {
        var node: Node
        let fields: RawElement
        /// In the whole tree; the root is 1.
        let depth: Int
        var branches: [Branch] = []
        var cut = false
        /// A later answer has replaced it.
        var replaced = false

        init(_ node: Node, _ fields: RawElement, depth: Int) {
            self.node = node
            self.fields = fields
            self.depth = depth
        }
    }

    /// Where an answer may have been cut.
    private struct Ends<Node> {
        /// As many children as were asked for, and how many that was.
        var full: [(branch: Branch<Node>, children: Int)] = []
        /// The last level, on the screen and off it.
        var seen: [Branch<Node>] = []
        var unseen: [Branch<Node>] = []
    }

    /// `nil`: an element has gone meanwhile, and `again` allows to start from the beginning.
    private mutating func read<Place, Node>(
        _ app: String, _ root: Place, _ source: TreeSource<Place, Node>, _ clock: () -> UInt64, _ untilMs: UInt64,
        _ requests: inout Int, again: Bool
    ) throws -> Reading? {
        var ends = Ends<Node>()
        var screen = Rect(x: 0, y: 0, width: 0, height: 0)
        var open = true

        /// Hangs the children of an answer under `branch`, down to where it may have been cut.
        func grow(_ branch: Branch<Node>, levels: Int, children: Int) {
            var stack = [(branch, 1)]
            while let (b, level) = stack.popLast() {
                let nodes = source.children(b.node)
                if nodes.isEmpty {
                    if level >= levels {
                        if Self.overlap(b.fields.frame, screen) != nil { ends.seen.append(b) } else { ends.unseen.append(b) }
                    }
                    continue
                }
                guard b.depth < UiTreeBuilder.maxDepth else {
                    b.cut = true
                    continue
                }
                if nodes.count >= children { ends.full.append((b, children)) }
                b.branches = nodes.map { Branch($0, source.fields($0), depth: b.depth + 1) }
                for next in b.branches.reversed() { stack.append((next, level + 1)) }
            }
        }

        /// The answer to a further request; `nil` when there is none, or no more may be sent.
        func ask(_ place: Place?, _ children: Int) throws -> (node: Node, levels: Int)? {
            guard open, let place, requests <= limits.requests, clock() < untilMs else { return nil }
            do {
                return try request(app, place, children, source, &requests)
            } catch TreeRequestFailure.notThere where again {
                throw TreeRequestFailure.notThere
            } catch TreeRequestFailure.noAnswer {
                // XCTest gives a request up, the app does not: everything asked now waits for it.
                open = false
                if children > limits.children {
                    tooMany[app] = (children, clock() &+ limits.memory.wholeMilliseconds)
                }
                return nil
            } catch {
                return nil
            }
        }

        /// Asks for the children of `branch` again, with more of them.
        func widen(_ branch: Branch<Node>, _ children: Int) throws {
            guard let answer = try ask(source.place(branch.node), children) else {
                branch.cut = true
                return
            }
            Self.replace(branch)
            branch.node = answer.node
            grow(branch, levels: answer.levels, children: children)
        }

        let first = try request(app, root, limits.children, source, &requests)
        let tree = Branch(first.node, source.fields(first.node), depth: 1)
        screen = tree.fields.frame.sanitized
        grow(tree, levels: first.levels, children: limits.children)
        guard tree.fields.elementType == XCUIElementTypeCode.application, Self.hasFrame(tree) else { throw TreeRequestFailure.empty }

        do {
            while true {
                if let end = ends.full.popLast() {
                    let branch = end.branch
                    if branch.replaced { continue }
                    let list = Self.lists.contains(branch.fields.elementType)
                    let name = "\(app) \(branch.fields.elementType) \(branch.depth) \(branch.fields.identifier)"
                    if end.children < limits.moreChildren, !(list && longLists.contains(name)), may(app, limits.moreChildren, clock) {
                        try widen(branch, limits.moreChildren)
                    } else if list, let place = source.place(branch.node), let cells = source.cellsOnScreen(place), !cells.isEmpty {
                        if longLists.count > 500 { longLists = [] }
                        longLists.insert(name)
                        var read: [Branch<Node>] = []
                        for cell in cells {
                            guard let answer = try ask(cell, limits.moreChildren) else {
                                branch.cut = true
                                continue
                            }
                            let new = Branch(answer.node, source.fields(answer.node), depth: branch.depth + 1)
                            grow(new, levels: answer.levels, children: limits.moreChildren)
                            read.append(new)
                        }
                        if !Self.cover(read.map(\.fields.frame), branch.fields.frame, screen, limits.cover) { branch.cut = true }
                        Self.join(read, to: branch)
                    } else if end.children < limits.allChildren, may(app, limits.allChildren, clock) {
                        try widen(branch, limits.allChildren)
                    } else {
                        branch.cut = true
                    }
                } else if let branch = ends.seen.popLast() ?? ends.unseen.popLast() {
                    if branch.replaced { continue }
                    guard let answer = try ask(source.place(branch.node), limits.children) else {
                        branch.cut = true
                        continue
                    }
                    branch.node = answer.node
                    grow(branch, levels: answer.levels, children: limits.children)
                } else {
                    break
                }
            }
        } catch TreeRequestFailure.notThere where again {
            return nil
        }
        let whole = RawElement.copyTree(tree, children: { $0.branches }, element: { branch in
            var fields = branch.fields
            fields.childrenCut = branch.cut
            return fields
        })
        return Reading(root: whole, requests: requests, levels: levels[app] ?? limits.levels[0])
    }

    /// One request, with fewer levels when the app refuses. What worked is remembered.
    private mutating func request<Place, Node>(
        _ app: String, _ place: Place, _ children: Int, _ source: TreeSource<Place, Node>, _ requests: inout Int
    ) throws -> (node: Node, levels: Int) {
        let first = levels[app] ?? limits.levels[0]
        for some in limits.levels where some <= first {
            requests += 1
            do {
                let node = try source.tree(place, some, children)
                if some < first { levels[app] = some }
                return (node, some)
            } catch TreeRequestFailure.tooDeep {
                continue
            }
        }
        throw TreeRequestFailure.tooDeep
    }

    /// Whether `app` may be asked for so many children.
    private func may(_ app: String, _ children: Int, _ clock: () -> UInt64) -> Bool {
        guard let limit = tooMany[app], clock() < limit.untilMs else { return true }
        return children < limit.children
    }

    private static let lists: Set<UInt> = [
        XCUIElementTypeCode.table, XCUIElementTypeCode.collectionView, XCUIElementTypeCode.outline, XCUIElementTypeCode.grid,
    ]

    private static func hasFrame<Node>(_ tree: Branch<Node>) -> Bool {
        var stack = [tree]
        while let b = stack.popLast() {
            let frame = b.fields.frame.sanitized
            if frame.width > 0, frame.height > 0 { return true }
            stack += b.branches
        }
        return false
    }

    /// Takes everything under `branch` out of the tree.
    private static func replace<Node>(_ branch: Branch<Node>) {
        var stack = branch.branches
        branch.branches = []
        while let b = stack.popLast() {
            b.replaced = true
            stack += b.branches
            b.branches = []
        }
    }

    /// Puts `cells` in the place of the same ones under `list`, and the others behind its last.
    private static func join<Node>(_ cells: [Branch<Node>], to list: Branch<Node>) {
        func same(_ a: RawElement, _ b: RawElement) -> Bool {
            a.elementType == b.elementType && a.identifier == b.identifier && a.frame == b.frame
        }
        for cell in cells {
            if let i = list.branches.firstIndex(where: { same($0.fields, cell.fields) }) {
                replace(list.branches[i])
                list.branches[i].replaced = true
                list.branches[i] = cell
            } else {
                list.branches.append(cell)
            }
        }
    }

    private static func overlap(_ a: Rect, _ b: Rect) -> Rect? {
        let (a, b) = (a.sanitized, b.sanitized)
        let (x, y) = (max(a.x, b.x), max(a.y, b.y))
        let (right, bottom) = (min(a.x + a.width, b.x + b.width), min(a.y + a.height, b.y + b.height))
        return right > x && bottom > y ? Rect(x: x, y: y, width: right - x, height: bottom - y) : nil
    }

    /// Whether `cells` reach over the part of `list` that is on the screen.
    private static func cover(_ cells: [Rect], _ list: Rect, _ screen: Rect, _ share: Double) -> Bool {
        guard let area = overlap(list, screen) else { return true }
        let parts = cells.compactMap { overlap($0, area) }
        guard let left = parts.map(\.x).min(), let top = parts.map(\.y).min(),
              let right = parts.map({ $0.x + $0.width }).max(), let bottom = parts.map({ $0.y + $0.height }).max() else { return false }
        return right - left >= area.width * share && bottom - top >= area.height * share
    }
}
