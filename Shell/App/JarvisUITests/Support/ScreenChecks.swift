import JarvisKit
import UIKit
import XCTest

/// What is checked on every picture of the gallery: Xcode's accessibility audit, and the rules
/// of the app that the audit does not cover or covers only in part.
///
/// - Every control has a name.
/// - Every control is at least 44 by 44 points to touch (Apple's Human Interface Guidelines,
///   "Hit targets"), except the parts of standard iOS controls, whose size is the system's.
/// - Nothing reaches past the left or right edge of the screen.
/// - No two controls and no two texts lie on each other.
/// - At the end of a page nothing is left behind the tab bar (`behindTabBar`).
///
/// A finding fails the test, unless `accepted` lists it as right as it is.
@MainActor
enum ScreenChecks {
    struct Finding {
        var text: String
        /// Whether it fails the test. The audit also reports things without saying where they are;
        /// those are only written down.
        var counts = true
    }

    /// Findings that contain `text`, on the screens whose name starts with `screen` (every screen
    /// when empty), and why they are no defect.
    struct Accepted {
        var screen = ""
        var text: String
        var reason: String
    }

    static let accepted: [Accepted] = [
        Accepted(text: "small: Button \"Sheet Grabber\"", reason: "iOS's own handle of a sheet"),
        Accepted(text: "small: Switch", reason: "iOS's own switch, 28 points high; the row around it is 44 or more"),
        Accepted(text: "hit region: Hit area is too small | Element", reason: "a line that VoiceOver reads as one, not a control"),
        Accepted(text: "hit region: Hit area is too small | Text", reason: "a text that can be selected, not a control"),
    ]

    // MARK: The app's own rules

    /// Smallest side of a control, in points.
    private static let minTarget: CGFloat = 44
    /// iOS draws a sheet that is not at its full height at 96 % of its size, with all that is on it.
    private static let sheetScale: CGFloat = 0.96
    /// Rounding of frames.
    private static let tolerance: CGFloat = 0.5
    /// The row of suggestions above the keyboard, which is not a part of the keyboard's element.
    private static let suggestionsHeight: CGFloat = 44

    private static let touchable: Set<XCUIElement.ElementType> = [
        .button, .switch, .toggle, .slider, .textField, .secureTextField, .searchField, .textView, .link, .picker, .datePicker, .stepper,
    ]
    /// Standard iOS controls, and parts that hold them, whose size is the system's own.
    private static let system: Set<XCUIElement.ElementType> = [
        .slider,
        .navigationBar, .tabBar, .toolbar, .keyboard, .statusBar, .stepper, .segmentedControl, .datePicker, .picker, .alert, .sheet,
    ]
    private static let scrolling: Set<XCUIElement.ElementType> = [.scrollView, .table, .collectionView]

    static func run(on root: any XCUIElementSnapshot) -> [Finding] {
        let screen = root.frame
        let keyboard = frame(of: .keyboard, in: root)
        let typing = keyboard.isNull ? screen.maxY : keyboard.minY - suggestionsHeight
        var lines: [String] = []
        var controls: [Node] = []
        var texts: [Node] = []
        for node in nodes(of: root) {
            let frame = node.frame
            guard !node.seen.isEmpty, node.seen.minY < typing - tolerance else { continue }
            let isControl = touchable.contains(node.type)
            guard isControl || node.type == .staticText else { continue }
            if frame.minX < screen.minX - tolerance || frame.maxX > screen.maxX + tolerance {
                lines.append("past the edge: \(node.description)")
            }
            // A part of a control (the knob of a switch in its row): the control itself counts.
            guard !node.isInside(touchable) else { continue }
            guard isControl else {
                // A row that VoiceOver reads as one text has the texts it is made of inside.
                if !node.holdsTexts { texts.append(node) }
                continue
            }
            if node.spokenName.isEmpty { lines.append("no name: \(node.description)") }
            guard !system.contains(node.type), !node.isInside(system) else { continue }
            let smallest = minTarget * sheetScale - tolerance
            if frame.width < smallest || frame.height < smallest { lines.append("small: \(node.description)") }
            controls.append(node)
        }
        lines += overlaps(controls, "controls") + overlaps(texts, "texts")
        return lines.map { Finding(text: $0) }
    }

    /// Pairs of which one covers more than a quarter of the other, of what can be seen of them.
    private static func overlaps(_ nodes: [Node], _ what: String) -> [String] {
        var lines: [String] = []
        for (i, a) in nodes.enumerated() {
            for b in nodes[(i + 1)...] {
                let common = a.seen.intersection(b.seen)
                guard !common.isNull else { continue }
                let smaller = min(a.seen.width * a.seen.height, b.seen.width * b.seen.height)
                if common.width * common.height > smaller / 4 {
                    lines.append("\(what) on each other: \(a.description) and \(b.description)")
                }
            }
        }
        return lines
    }

    /// What the tab bar covers. Only a finding when the page cannot scroll any further: until
    /// then content passes under the bar.
    static func behindTabBar(in root: any XCUIElementSnapshot) -> [Finding] {
        let bar = frame(of: .tabBar, in: root)
        return nodes(of: root).filter { node in
            (touchable.contains(node.type) || node.type == .staticText) && !node.isInside([.tabBar])
                && !node.seen.isEmpty && bar.contains(CGPoint(x: node.seen.midX, y: node.seen.midY))
        }.map { Finding(text: "behind the tab bar: \($0.description)") }
    }

    /// Whether the middle of this element is on the screen, in its scroll view and not under a bar.
    static func canBeSeen(_ identifier: String, in root: any XCUIElementSnapshot) -> Bool {
        let area = open(root)
        return nodes(of: root).contains { node in
            node.identifier == identifier && node.seen.contains(CGPoint(x: node.frame.midX, y: node.frame.midY))
                && node.frame.midY > area.lowerBound && node.frame.midY < area.upperBound
        }
    }

    // MARK: Xcode's audit

    /// All but two kinds of it. `dynamicType` and `textClipped` make the text of the running app
    /// larger to look at it: that scrolls the page back to its top, and they then report every row
    /// that is laid out differently at large sizes, and every title set a little tighter than the
    /// system's default. On 24 December 2026 they reported 140 texts on the pictures of two
    /// iPhones, none of which is cut off. What large text does is on the pictures themselves, and
    /// SourceRulesTests finds a font that does not grow.
    private static let audited: XCUIAccessibilityAuditType = [.contrast, .elementDetection, .hitRegion, .sufficientElementDescription, .trait]

    /// What text needs (WCAG 2.2, 1.4.3).
    private static let minContrast = 4.5

    /// Xcode's audit of the page in front, of which `root` is the snapshot and `picture` the
    /// picture (PNG).
    static func audit(_ app: XCUIApplication, seen root: any XCUIElementSnapshot, in picture: Data) -> [Finding] {
        let area = open(root)
        // By place: an issue names its element, and that is asked for its frame.
        let uncovered = Set(nodes(of: root).filter { node in
            node.seen == node.frame && node.frame.minY >= area.lowerBound && node.frame.maxY <= area.upperBound
        }.map { place($0.frame) })
        var found: [Finding] = []
        do {
            try app.performAccessibilityAudit(for: audited) { issue in
                var line = "audit, \(name(of: issue.auditType)): \(issue.compactDescription)"
                guard let element = issue.element, element.exists else {
                    found.append(Finding(text: line, counts: false))
                    return true
                }
                let frame = element.frame
                line += " | \(typeName(element.elementType)) \"\(element.label)\" id=\(element.identifier) \(place(frame))"
                var counts = element.isEnabled
                if issue.auditType == .contrast {
                    // The audit estimates; the picture shows what there is (`PictureContrast`).
                    let measured = contrast(at: frame, of: root.frame, in: picture)
                    if let measured { line += String(format: ", %.1f:1 in the picture", measured) }
                    // What is half under a bar has the bar's glass on it, and no contrast of its own.
                    counts = counts && uncovered.contains(place(frame)) && (measured ?? 0) < minContrast
                }
                found.append(Finding(text: line, counts: counts))
                return true
            }
        } catch {
            found.append(Finding(text: "audit: could not run (\(error))"))
        }
        return found
    }

    /// The contrast of what a picture of the `screen` shows at `frame`.
    private static func contrast(at frame: CGRect, of screen: CGRect, in picture: Data) -> Double? {
        guard let whole = UIImage(data: picture)?.cgImage, screen.width > 0 else { return nil }
        let scale = CGFloat(whole.width) / screen.width
        let place = CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale, height: frame.height * scale)
        guard let part = whole.cropping(to: place.integral), let sRGB = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        var pixels = [UInt8](repeating: 0, count: part.width * part.height * 4)
        let drawn = pixels.withUnsafeMutableBytes { bytes in
            guard let context = CGContext(data: bytes.baseAddress, width: part.width, height: part.height, bitsPerComponent: 8,
                                          bytesPerRow: part.width * 4, space: sRGB, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
            else { return false }
            context.draw(part, in: CGRect(x: 0, y: 0, width: part.width, height: part.height))
            return true
        }
        return drawn ? PictureContrast.ratio(rgba: pixels) : nil
    }

    private static func name(of type: XCUIAccessibilityAuditType) -> String {
        switch type {
        case .contrast: "contrast"
        case .elementDetection: "element detection"
        case .hitRegion: "hit region"
        case .sufficientElementDescription: "description"
        case .trait: "trait"
        default: "type \(type.rawValue)"
        }
    }

    // MARK: Reading a snapshot

    /// What VoiceOver says on the screen in front, in its order, one line each. XCUITest does
    /// not tell which elements VoiceOver stops at; this is everything with words that is not a
    /// part of a control.
    static func reading(of root: any XCUIElementSnapshot) -> [String] {
        nodes(of: root).compactMap { node in
            guard !node.ancestors.isEmpty, node.type != .window, node.frame.intersects(root.frame), !node.isInside(touchable) else { return nil }
            var parts = [node.spokenName]
            guard !parts[0].isEmpty else { return nil }
            if !node.value.isEmpty, node.value != parts[0] { parts.append("value \"\(node.value)\"") }
            if node.isSelected { parts.append("selected") }
            if !node.isEnabled { parts.append("not available") }
            return "\(typeName(node.type)): \(parts.joined(separator: ", "))"
        }
    }

    /// The identifiers that start with `prefix`, in the order VoiceOver meets them.
    static func order(of app: XCUIApplication, identifiersStartingWith prefix: String) -> [String] {
        guard let root = try? app.snapshot() else { return [] }
        var found: [String] = []
        for node in nodes(of: root) where node.identifier.hasPrefix(prefix) && !found.contains(node.identifier) {
            found.append(node.identifier)
        }
        return found
    }

    /// One element, with what lies above it.
    @MainActor
    private struct Node {
        var type: XCUIElement.ElementType
        var identifier: String
        var label: String
        var value: String
        /// What VoiceOver would say for a control: its label, else a field's placeholder or value.
        var spokenName: String
        var isEnabled: Bool
        var isSelected: Bool
        var frame: CGRect
        /// The part of the frame that is on the screen and inside the scroll views around it.
        var seen: CGRect
        var ancestors: [XCUIElement.ElementType]
        var holdsTexts: Bool

        func isInside(_ types: Set<XCUIElement.ElementType>) -> Bool { ancestors.contains(where: types.contains) }

        var description: String { "\(typeName(type)) \"\(label)\" id=\(identifier) \(place(frame))" }
    }

    /// Every element, parents first, in reading order.
    private static func nodes(of root: any XCUIElementSnapshot) -> [Node] {
        var found: [Node] = []
        func add(_ node: any XCUIElementSnapshot, inside ancestors: [XCUIElement.ElementType], clip: CGRect) {
            let children = node.children
            let value = node.value as? String ?? ""
            let names = [node.label, node.title, node.placeholderValue ?? "", value]
            let seen = node.frame.intersection(clip)
            found.append(Node(
                type: node.elementType, identifier: node.identifier, label: node.label, value: value,
                spokenName: names.first { !$0.trimmingCharacters(in: .whitespaces).isEmpty } ?? "",
                isEnabled: node.isEnabled, isSelected: node.isSelected, frame: node.frame,
                seen: seen.isNull ? .zero : seen, ancestors: ancestors,
                holdsTexts: children.contains { $0.elementType == .staticText }
            ))
            let inner = scrolling.contains(node.elementType) ? node.frame.intersection(clip) : clip
            for child in children { add(child, inside: ancestors + [node.elementType], clip: inner.isNull ? .zero : inner) }
        }
        add(root, inside: [], clip: root.frame)
        return found
    }

    /// The frame of the first element of this type, `.null` when there is none.
    private static func frame(of type: XCUIElement.ElementType, in root: any XCUIElementSnapshot) -> CGRect {
        nodes(of: root).first { $0.type == type }?.frame ?? .null
    }

    /// From the bottom of the navigation bar to the top of the tab bar.
    private static func open(_ root: any XCUIElementSnapshot) -> ClosedRange<CGFloat> {
        let top = frame(of: .navigationBar, in: root), bottom = frame(of: .tabBar, in: root)
        let from = top.isNull ? root.frame.minY : top.maxY
        return from...max(from, bottom.isNull ? root.frame.maxY : bottom.minY)
    }

    private static func place(_ frame: CGRect) -> String {
        "x \(Int(frame.minX)) y \(Int(frame.minY)) \(Int(frame.width.rounded()))×\(Int(frame.height.rounded()))"
    }

    /// `ElementType` prints as its raw number: the ones met here, by name.
    private static func typeName(_ type: XCUIElement.ElementType) -> String {
        switch type {
        case .button: "Button"
        case .switch, .toggle: "Switch"
        case .slider: "Slider"
        case .textField: "TextField"
        case .secureTextField: "SecureTextField"
        case .searchField: "SearchField"
        case .textView: "TextView"
        case .link: "Link"
        case .stepper: "Stepper"
        case .datePicker: "DatePicker"
        case .picker: "Picker"
        case .staticText: "Text"
        case .image: "Image"
        case .segmentedControl: "SegmentedControl"
        default: "Element(\(type.rawValue))"
        }
    }
}
