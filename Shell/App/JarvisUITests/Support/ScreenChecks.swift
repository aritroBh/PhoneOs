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
/// Each finding is one line. `accepted` lists the ones that are right as they are, with the
/// reason.
@MainActor
enum ScreenChecks {
    /// A finding that is not a defect: all lines that contain `text` on the screens whose name
    /// starts with `screen` (every screen when empty).
    struct Accepted {
        var screen = ""
        var text: String
        var reason: String
    }

    static let accepted: [Accepted] = []

    /// The findings on the screen in front, accepted ones left out.
    static func run(on app: XCUIApplication, screen: String) -> [String] {
        (controls(app) + audit(app)).filter { line in
            !accepted.contains { screen.hasPrefix($0.screen) && line.contains($0.text) }
        }
    }

    /// Type, identifier, name and place of everything there is, to tell when a screen rests and
    /// when scrolling no longer moves it.
    static func layout(of app: XCUIApplication) -> [String] {
        guard let root = try? app.snapshot() else { return [] }
        var lines: [String] = []
        visit(root, inside: []) { node, _ in lines.append(describe(node)) }
        return lines
    }

    /// What VoiceOver says on the screen in front, in its order, one line each. XCUITest does
    /// not tell which elements VoiceOver stops at; this is everything with words that is not a
    /// part of a control.
    static func reading(of app: XCUIApplication) -> [String] {
        guard let root = try? app.snapshot() else { return ["the screen could not be read"] }
        var lines: [String] = []
        visit(root, inside: []) { node, ancestors in
            guard !ancestors.isEmpty, node.elementType != .window, node.frame.intersects(root.frame),
                  !ancestors.contains(where: touchable.contains) else { return }
            var parts = [spokenName(node)]
            if let value = node.value as? String, !value.isEmpty, value != parts[0] { parts.append("value \"\(value)\"") }
            guard !parts[0].isEmpty else { return }
            if node.isSelected { parts.append("selected") }
            if !node.isEnabled { parts.append("not available") }
            lines.append("\(typeName(node.elementType)): \(parts.joined(separator: ", "))")
        }
        return lines
    }

    /// The identifiers that start with `prefix`, in the order VoiceOver meets them.
    static func order(of app: XCUIApplication, identifiersStartingWith prefix: String) -> [String] {
        guard let root = try? app.snapshot() else { return [] }
        var found: [String] = []
        visit(root, inside: []) { node, _ in
            if node.identifier.hasPrefix(prefix), !found.contains(node.identifier) { found.append(node.identifier) }
        }
        return found
    }

    /// What the tab bar covers. Only a finding when the page cannot scroll any further: until
    /// then content passes under the bar.
    static func behindTabBar(on app: XCUIApplication) -> [String] {
        guard let root = try? app.snapshot() else { return ["the screen could not be read"] }
        var bar = CGRect.null
        visit(root, inside: []) { node, _ in
            if node.elementType == .tabBar { bar = node.frame }
        }
        var lines: [String] = []
        visit(root, inside: []) { node, ancestors in
            guard touchable.contains(node.elementType) || node.elementType == .staticText, !ancestors.contains(.tabBar),
                  !node.frame.isEmpty, bar.contains(CGPoint(x: node.frame.midX, y: node.frame.midY)) else { return }
            lines.append("behind the tab bar: \(describe(node))")
        }
        return lines
    }

    // MARK: Xcode's audit

    private static func audit(_ app: XCUIApplication) -> [String] {
        var lines: [String] = []
        do {
            try app.performAccessibilityAudit(for: .all) { issue in
                var line = "audit, \(name(of: issue.auditType)): \(issue.compactDescription)"
                if let element = issue.element, element.exists {
                    line += " | \(typeName(element.elementType)) \"\(element.label)\" id=\(element.identifier) \(place(element.frame))"
                }
                lines.append(line)
                return true
            }
        } catch {
            lines.append("audit: could not run (\(error))")
        }
        return lines
    }

    private static func name(of type: XCUIAccessibilityAuditType) -> String {
        switch type {
        case .contrast: "contrast"
        case .elementDetection: "element detection"
        case .hitRegion: "hit region"
        case .sufficientElementDescription: "description"
        case .dynamicType: "text size"
        case .textClipped: "clipped text"
        case .trait: "trait"
        default: "type \(type.rawValue)"
        }
    }

    // MARK: The app's own rules

    /// Smallest side of a control, in points.
    private static let minTarget: CGFloat = 44
    /// Rounding of frames.
    private static let tolerance: CGFloat = 0.5

    private static let touchable: Set<XCUIElement.ElementType> = [
        .button, .switch, .toggle, .slider, .textField, .secureTextField, .searchField, .textView, .link, .picker, .datePicker, .stepper,
    ]
    /// Standard iOS controls, and parts that hold them, whose size is the system's own.
    private static let system: Set<XCUIElement.ElementType> = [
        .slider,
        .navigationBar, .tabBar, .toolbar, .keyboard, .statusBar, .stepper, .segmentedControl, .datePicker, .picker, .alert, .sheet,
    ]

    private static func controls(_ app: XCUIApplication) -> [String] {
        guard let root = try? app.snapshot() else { return ["the screen could not be read"] }
        let screen = root.frame
        var lines: [String] = []
        var controls: [any XCUIElementSnapshot] = []
        var texts: [any XCUIElementSnapshot] = []
        visit(root, inside: []) { node, ancestors in
            let frame = node.frame
            guard frame.width > 0, frame.height > 0, frame.intersects(screen) else { return }
            let isControl = touchable.contains(node.elementType)
            guard isControl || node.elementType == .staticText else { return }
            let standard = system.contains(node.elementType) || ancestors.contains { system.contains($0) }
            if frame.minX < screen.minX - tolerance || frame.maxX > screen.maxX + tolerance {
                lines.append("past the edge: \(describe(node))")
            }
            guard isControl else {
                if !ancestors.contains(where: touchable.contains) { texts.append(node) }
                return
            }
            // A part of a control (the knob of a switch in its row): the control itself counts.
            guard !ancestors.contains(where: touchable.contains) else { return }
            if spokenName(node).isEmpty { lines.append("no name: \(describe(node))") }
            guard !standard else { return }
            if frame.width < minTarget - tolerance || frame.height < minTarget - tolerance {
                lines.append("small: \(describe(node))")
            }
            controls.append(node)
        }
        lines += overlaps(controls, "controls") + overlaps(texts, "texts")
        return lines
    }

    /// Pairs of which one covers more than a quarter of the other.
    private static func overlaps(_ nodes: [any XCUIElementSnapshot], _ what: String) -> [String] {
        var lines: [String] = []
        for (i, a) in nodes.enumerated() {
            for b in nodes[(i + 1)...] {
                let common = a.frame.intersection(b.frame)
                guard !common.isNull else { continue }
                let smaller = min(a.frame.width * a.frame.height, b.frame.width * b.frame.height)
                if common.width * common.height > smaller / 4 {
                    lines.append("\(what) on each other: \(describe(a)) and \(describe(b))")
                }
            }
        }
        return lines
    }

    // MARK: Reading a snapshot

    /// Every node with the types above it, parents first, in reading order.
    private static func visit(_ node: any XCUIElementSnapshot, inside ancestors: [XCUIElement.ElementType],
                              _ body: (any XCUIElementSnapshot, [XCUIElement.ElementType]) -> Void) {
        body(node, ancestors)
        for child in node.children { visit(child, inside: ancestors + [node.elementType], body) }
    }

    /// What VoiceOver would say for a control: its label, else a field's placeholder or value.
    private static func spokenName(_ node: any XCUIElementSnapshot) -> String {
        [node.label, node.title, node.placeholderValue ?? "", node.value as? String ?? ""]
            .first { !$0.trimmingCharacters(in: .whitespaces).isEmpty } ?? ""
    }

    private static func describe(_ node: any XCUIElementSnapshot) -> String {
        "\(typeName(node.elementType)) \"\(node.label)\" id=\(node.identifier) \(place(node.frame))"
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
