import Foundation
import XCTest
import JarvisCore
import JarvisKit

/// An app's tree by one request to XCTest's accessibility client, the way `XCUIElement.snapshot()`
/// goes inside. Asked directly it takes a depth, a number of children and a time limit that
/// holds: with 5 s set, an app that hung for 15 s cost 5.007 s, and the Home Screen could be read
/// 8 ms later; `snapshot()` waited 14.8 s
/// (https://github.com/leeguooooo/iphone-use/blob/main/docs/qa/2026-11-30-ax-timeout.md).
/// `BoundedReader` decides what is asked.
///
/// `nil` when this version of XCTest has no such request (`PrivateCalls`); the runner then takes
/// `snapshot()` as before.
@MainActor
struct DirectTree {
    struct Node {
        let snapshot: any XCUIElementSnapshot
    }

    private typealias Request = @convention(c) (
        AnyObject, Selector, AnyObject, AnyObject, AnyObject, AutoreleasingUnsafeMutablePointer<NSError?>?
    ) -> AnyObject?
    private typealias Attributes = @convention(c) (
        AnyObject, Selector, AnyObject, AnyObject, AutoreleasingUnsafeMutablePointer<NSError?>?
    ) -> AnyObject?
    private typealias Hit = @convention(c) (AnyObject, Selector, CGPoint, AutoreleasingUnsafeMutablePointer<NSError?>?) -> AnyObject?
    private typealias SetLimit = @convention(c) (AnyObject, Selector, Double, AutoreleasingUnsafeMutablePointer<NSError?>?) -> Bool
    private typealias Limit = @convention(c) (AnyObject, Selector) -> Double

    /// What is asked about each element. Few, because each costs time in the other app: whether
    /// an element can be touched, for one, makes a read take minutes. `Traits` holds "enabled"
    /// and "selected". XCTest ignores a name it does not know.
    private static let facts = [
        "ElementType", "Identifier", "Label", "Value", "PlaceholderValue", "Frame", "Traits", "HasNativeFocus",
    ].map { "XC_kAXXCAttribute" + $0 } as NSArray
    private static let visibleCells = ["XC_kAXXCAttributeVisibleCells"] as NSArray

    private let client: NSObject
    private let request: (code: Request, name: Selector)
    private let attributes: (code: Attributes, name: Selector)?
    private let hit: (code: Hit, name: Selector)?
    /// The time limit where iOS keeps it, …
    private let setLimit: (code: SetLimit, name: Selector)?
    private let limit: (code: Limit, name: Selector)?
    /// … and where the runner's own side of XCTest does: with Xcode 27 it has 60 s, whatever the
    /// other one was told (the source above).
    private static let ownLimit = PrivateCalls.limit("_XCTAXIPCTimeout", "_XCTSetAXIPCTimeout")
    private let permission: AutomationPermission

    init?(permission: AutomationPermission) {
        let (ask, tell) = ("requestSnapshotForElement:attributes:parameters:error:", "attributesForElement:attributes:error:")
        let (set, get) = ("_setAXTimeout:error:", "AXTimeout")
        let point = "accessibilityElementForElementAtPoint:error:"
        guard let client = PrivateCalls.client()?.client,
              let request = PrivateCalls.code(client, ask, types: "@@:@@@^@") else { return nil }
        self.client = client
        self.permission = permission
        self.request = (unsafeBitCast(request, to: Request.self), NSSelectorFromString(ask))
        setLimit = PrivateCalls.code(client, set, types: "B@:d^@").map {
            (unsafeBitCast($0, to: SetLimit.self), NSSelectorFromString(set))
        }
        limit = PrivateCalls.code(client, get, types: "d@:").map {
            (unsafeBitCast($0, to: Limit.self), NSSelectorFromString(get))
        }
        attributes = PrivateCalls.code(client, tell, types: "@@:@@^@").map {
            (unsafeBitCast($0, to: Attributes.self), NSSelectorFromString(tell))
        }
        hit = PrivateCalls.code(client, point, types: "@@:{CGPoint=dd}^@").map {
            (unsafeBitCast($0, to: Hit.self), NSSelectorFromString(point))
        }
    }

    /// Asks that every request ends after `seconds`, and says what came of it. `undo` gives the
    /// runner's own side its usual limit back, which counts for XCTest's other questions too.
    func endRequests(after seconds: Double) -> (limit: RequestLimit, undo: () -> Void) {
        var refusal: String?
        if let setLimit {
            var error: NSError?
            do {
                let taken = try PrivateCalls.catching { setLimit.code(client, setLimit.name, seconds, &error) }
                if !taken { refusal = error.map(RequestLimit.words) ?? "no reason given" }
            } catch {
                refusal = (error as? PrivateCalls.Raised)?.name ?? "raised"
            }
        } else {
            refusal = "XCTest has no call for it"
        }
        guard let own = Self.ownLimit else {
            return (RequestLimit(wanted: seconds, refusal: refusal, own: limit.map { $0.code(client, $0.name) }), {})
        }
        let usual = own.read()
        own.set(seconds)
        return (RequestLimit(wanted: seconds, refusal: refusal, own: own.read()), { own.set(usual) })
    }

    /// Names `app` in a request; `nil` when it does not run.
    func place(of app: XCUIApplication) -> NSObject? {
        // XCTest looks for the app's process when it is asked for its state.
        guard app.state.rawValue >= XCUIApplication.State.runningBackgroundSuspended.rawValue else { return nil }
        return PrivateCalls.object(app, "accessibilityElement") as? NSObject
    }

    /// XCTest's own way to the element at a point raised once: it is not taken again.
    private static var hitRaises = false
    /// Why the last question for a point had no answer, for the tests.
    private(set) static var noHit: String?
    #if targetEnvironment(simulator)
    /// What XCTest's own way said when it raised.
    private(set) static var hitReason: String?
    #endif

    /// The process of the element at a point of the upright screen; `nil` when iOS does not tell.
    /// One question of about 25 ms on an iPhone, whatever the size of the app's tree.
    func process(atX x: Double, y: Double) -> Int32? {
        let point = CGPoint(x: x, y: y)
        if let hit, !Self.hitRaises {
            var error: NSError?
            do {
                let element = try PrivateCalls.catching { hit.code(client, hit.name, point, &error) }
                if let process = (element as? NSObject).flatMap({ PrivateCalls.process(of: $0) }) { return process }
            } catch {
                Self.hitRaises = true
                #if targetEnvironment(simulator)
                Self.hitReason = (error as? PrivateCalls.Raised)?.reason
                #endif
            }
        }
        var why: NSString?
        let element = JarvisElementAtPoint(point, 0.3, &why) as? NSObject
        Self.noHit = why as String?
        return element.flatMap { PrivateCalls.process(of: $0) }
    }

    /// The processes of the apps iOS counts as active.
    var activeProcesses: [Int32] {
        (PrivateCalls.object(client, "activeApplications") as? [NSObject] ?? []).compactMap { PrivateCalls.process(of: $0) }
    }

    var source: TreeSource<NSObject, Node> {
        TreeSource(
            tree: { try tree(under: $0, levels: $1, children: $2) },
            place: { ($0.snapshot as? NSObject).flatMap { PrivateCalls.object($0, "accessibilityElement") as? NSObject } },
            children: { $0.snapshot.children.map { Node(snapshot: $0) } },
            fields: { SnapshotCopy.one($0.snapshot) },
            cellsOnScreen: { cells(of: $0) }
        )
    }

    private func tree(under place: NSObject, levels: Int, children: Int) throws -> Node {
        var bounds = PrivateCalls.object(client, "defaultParameters") as? [String: Any] ?? [:]
        bounds["maxDepth"] = levels
        bounds["maxChildren"] = children
        var error: NSError?
        let answer: AnyObject?
        do {
            answer = try PrivateCalls.catching { request.code(client, request.name, place, Self.facts, bounds as NSDictionary, &error) }
        } catch let raised as PrivateCalls.Raised {
            throw TreeRequestFailure.other(raised.name)
        }
        guard let answer = answer as? NSObject else {
            guard let error else { throw TreeRequestFailure.empty }
            permission.heard(String(describing: error))
            throw TreeRequestFailure(error)
        }
        // The tree itself, or an object that holds it.
        guard let snapshot = Self.snapshot(answer) ?? (PrivateCalls.object(answer, "rootElementSnapshot") as? NSObject).flatMap(Self.snapshot)
        else { throw TreeRequestFailure.empty }
        return Node(snapshot: snapshot)
    }

    private static let getters = [
        "children", "elementType", "identifier", "label", "value", "placeholderValue", "title", "frame", "isEnabled", "isSelected",
    ].map(NSSelectorFromString)

    /// `object` as what `snapshot()` returns. Asked for each getter instead of for the protocol,
    /// which this class of XCTest's need not name.
    private static func snapshot(_ object: NSObject) -> (any XCUIElementSnapshot)? {
        guard getters.allSatisfy({ object.responds(to: $0) }) else { return nil }
        return unsafeBitCast(object, to: (any XCUIElementSnapshot).self)
    }

    private func cells(of list: NSObject) -> [NSObject]? {
        guard let attributes else { return nil }
        var error: NSError?
        let answer = try? PrivateCalls.catching { attributes.code(client, attributes.name, list, Self.visibleCells, &error) }
        return (answer as? NSDictionary)?.allValues.lazy.compactMap { $0 as? [NSObject] }.first
    }
}
