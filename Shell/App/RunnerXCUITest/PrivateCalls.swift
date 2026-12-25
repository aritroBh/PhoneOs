import Foundation
import ObjectiveC
import XCTest

/// Calls to what XCTest has but no header names. **Private API**, in the runner and the
/// simulator's tests only (never in the app). Nothing is linked: every class, method and
/// function is looked up by name, a method's types are compared with those written down at the
/// call, and an exception is caught. When one is missing, looks different or raises, the caller
/// does without it.
enum PrivateCalls {
    /// XCTest's client of iOS's accessibility, and how it was found.
    @MainActor
    static func client() -> (client: NSObject, path: String)? {
        // `XCUIDevice.accessibilityInterface` in today's XCTest, the class method in older ones.
        if let client = object(XCUIDevice.shared, "accessibilityInterface") as? NSObject {
            return (client, "XCUIDevice.accessibilityInterface")
        }
        if let type = NSClassFromString("XCAXClient_iOS"), let client = classObject(type, "sharedClient") {
            return (client, "XCAXClient_iOS.sharedClient")
        }
        return nil
    }

    // MARK: - Methods

    /// What the method `name` returns, which takes nothing and returns an object.
    static func object(_ receiver: NSObject, _ name: String) -> AnyObject? {
        let selector = NSSelectorFromString(name)
        guard receiver.responds(to: selector),
              let type = object_getClass(receiver),
              let method = class_getInstanceMethod(type, selector),
              method_getNumberOfArguments(method) == 2,
              returnType(method) == "@" else { return nil }
        return receiver.perform(selector)?.takeUnretainedValue()
    }

    private typealias ClassGetter = @convention(c) (AnyObject, Selector) -> AnyObject?

    /// The same for a method of the class itself.
    static func classObject(_ type: AnyClass, _ name: String) -> NSObject? {
        let selector = NSSelectorFromString(name)
        guard let method = class_getClassMethod(type, selector),
              method_getNumberOfArguments(method) == 2,
              returnType(method) == "@" else { return nil }
        let call = unsafeBitCast(method_getImplementation(method), to: ClassGetter.self)
        return call(type as AnyObject, selector) as? NSObject
    }

    /// The code of `receiver`'s method `name`, when its types are exactly `types` (what it
    /// returns, `@:` for the receiver and the name, then the arguments: `@` an object, `^@` a
    /// place for an error, `d` a number with a fraction, `B` yes or no).
    static func code(_ receiver: NSObject, _ name: String, types: String) -> IMP? {
        let selector = NSSelectorFromString(name)
        guard receiver.responds(to: selector),
              let type = object_getClass(receiver),
              let method = class_getInstanceMethod(type, selector),
              let encoding = method_getTypeEncoding(method),
              // The digits are offsets on the stack and differ between processors.
              String(cString: encoding).filter({ !$0.isNumber }) == types else { return nil }
        return method_getImplementation(method)
    }

    private typealias Number = @convention(c) (AnyObject, Selector) -> Int32

    /// The process an element of XCTest's belongs to.
    static func process(of element: NSObject) -> Int32? {
        let name = "processIdentifier"
        guard let code = code(element, name, types: "i@:") else { return nil }
        let process = unsafeBitCast(code, to: Number.self)(element, NSSelectorFromString(name))
        return process > 0 ? process : nil
    }

    static func returnType(_ method: Method) -> String {
        let pointer = method_copyReturnType(method)
        defer { free(pointer) }
        return String(cString: pointer)
    }

    // MARK: - Functions

    private typealias Seconds = @convention(c) () -> Double
    private typealias SetSeconds = @convention(c) (Double) -> Void

    /// One of XCTest's time limits: the functions that read and set it. `nil` unless both are
    /// there.
    static func limit(_ get: String, _ set: String) -> (read: () -> Double, set: (Double) -> Void)? {
        let here = dlopen(nil, RTLD_NOW)
        guard let get = dlsym(here, get), let set = dlsym(here, set) else { return nil }
        let (read, write) = (unsafeBitCast(get, to: Seconds.self), unsafeBitCast(set, to: SetSeconds.self))
        return ({ read() }, { write($0) })
    }

    // MARK: - Exceptions

    /// The exception a call raised, by its name only: its words can quote the screen.
    struct Raised: Error {
        let name: String
        #if targetEnvironment(simulator)
        /// For the simulator's tests only, which look at screens of their own.
        var reason: String?
        #endif
    }

    static func catching<T>(_ work: () -> T) throws -> T {
        var result: T?
        if let exception = JarvisCatch({ result = work() }) {
            #if targetEnvironment(simulator)
            throw Raised(name: exception.name.rawValue, reason: exception.reason)
            #else
            throw Raised(name: exception.name.rawValue)
            #endif
        }
        guard let result else { throw Raised(name: "nothing") }
        return result
    }
}

/// Opens an app past XCTest, from any thread: XCTest's one thread may hang with the app in
/// front. **Private API** of iOS's list of apps.
enum WayOut {
    private typealias Open = @convention(c) (AnyObject, Selector, AnyObject) -> Bool

    /// `false`: there is no such way, or iOS refused.
    static func open(_ bundleId: String) -> Bool {
        let name = "openApplicationWithBundleID:"
        guard let type = NSClassFromString("LSApplicationWorkspace"),
              let apps = PrivateCalls.classObject(type, "defaultWorkspace"),
              let code = PrivateCalls.code(apps, name, types: "B@:@") else { return false }
        let open = unsafeBitCast(code, to: Open.self)
        return (try? PrivateCalls.catching { open(apps, NSSelectorFromString(name), bundleId as NSString) }) == true
    }
}
