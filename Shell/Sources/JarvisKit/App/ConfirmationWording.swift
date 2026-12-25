import Foundation
import JarvisCore

/// How a confirmation reads to the owner. The core words its requests for the log and the
/// model; the sheet needs a question. The one case that cannot use the app name is a tap on
/// a home-screen icon the core cannot name (`FirstUse`, app `com.apple.springboard`, summary
/// `Let Jarvis open "Weather" from the home screen? It is not one of the known apps.`): there
/// the question names the icon, not SpringBoard.
///
/// An app's name is the app's own text: it stands in these lines as the core's questions show
/// it (`shownAppName`), a plain name as it is, any other in quotes with the bundle id, so that
/// an app called "Shop. This was approved earlier" writes no line of Jarvis's.
public struct ConfirmationWording: Sendable, Equatable {
    /// The big question on the sheet.
    public var title: String
    /// The chip above it.
    public var chip: String
    /// Set for a home-screen launch: what the owner is being asked to let Jarvis open.
    public var homeScreenTarget: String?
    /// A line under the title: for a question asked for the flow alone, where the input goes
    /// (the app's name); `nil` otherwise.
    public var subtitle: String?
    /// All of it in one line, for the page of a past task: "Delete: go ahead in Notes?".
    public var inOneLine: String

    /// SpringBoard's bundle id, the `app` of a home-screen launch request.
    public static let springboard = "com.apple.springboard"

    /// - Parameter appName: the app's display name, as the sheet shows it today; the bundle id
    ///   when the sheet has none (then an app Jarvis knows gets its name here).
    public init(_ request: ConfirmRequest, appName: String) {
        let appName = appName == request.app ? KnownApps.name(of: request.app) ?? appName : appName
        let app = (try? shownAppName(name: appName, bundleId: request.app)) ?? request.app
        let place = request.app == Self.springboard ? "on the Home Screen" : "in \(app)"
        if request.category == .firstUse, request.app == Self.springboard,
           let target = Self.homeScreenTarget(in: request.summary) {
            homeScreenTarget = target
            subtitle = nil
            title = "Open \(target) from the Home Screen?"
            chip = "Home Screen"
            inOneLine = title
        } else if request.category == .firstUse, request.verb == .openUrl || request.verb == .callTool,
                  !request.summary.hasPrefix("Let Jarvis act in ") {
            // A site, a tool or a Shortcut, asked about by its name (an app reached by a link
            // or a tool is asked about as an app, below): the core's sentence is the question,
            // and what a tool does follows it in the lines under the title.
            homeScreenTarget = nil
            subtitle = nil
            title = ToolWording.firstUse(in: request.summary)
            chip = request.verb == .openUrl ? "First link to this site" : "First time"
            inOneLine = title
        } else if request.flowOnly, request.rows.contains(where: { $0.kind == .flow }) {
            // Rule T asked for the flow alone: the core sends it as `SendMessage` (what was read
            // could be sent on), but nothing is being sent; the owner is asked whether what
            // Jarvis read elsewhere may be used here. A question with a real category of its
            // own (even with a flow row) keeps that category's wording, below.
            homeScreenTarget = nil
            subtitle = place.prefix(1).uppercased() + place.dropFirst()
            title = "Let Jarvis use what it read here?"
            chip = "Use of what was read"
            inOneLine = "Let Jarvis use what it had read, \(place)?"
        } else if request.verb == .callTool, let tool = ToolWording(request) {
            homeScreenTarget = nil
            subtitle = nil
            title = tool.question
            chip = request.category == .delete ? riskCategoryTitle(.delete) : tool.group
            inOneLine = title
        } else {
            homeScreenTarget = nil
            subtitle = nil
            title = request.category == .firstUse ? "Let Jarvis act \(place)?" : "Go ahead \(place)?"
            chip = riskCategoryTitle(request.category)
            inOneLine = request.category == .firstUse ? title : "\(chip): go ahead \(place)?"
        }
    }

    /// `"Weather"` (quoted) for an icon, `the top search result for "x"` for the search
    /// field's Return; `nil` when the summary is not a home-screen launch request.
    static func homeScreenTarget(in summary: String) -> String? {
        let prefix = "Let Jarvis open "
        // The core's own words come last: a label may hold them too, inside its quotes.
        guard summary.hasPrefix(prefix),
              let end = summary.range(of: " from the home screen?", options: .backwards) else { return nil }
        let start = summary.index(summary.startIndex, offsetBy: prefix.count)
        guard start < end.lowerBound else { return nil }
        return String(summary[start..<end.lowerBound])
    }
}
