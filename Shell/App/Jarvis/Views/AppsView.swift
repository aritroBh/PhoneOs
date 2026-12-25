import SwiftUI
import JarvisKit

/// Apps: for each app the ways Jarvis can get in (screen, app actions, direct; only what
/// this build really has) and its trust level; then runner and model status and the runner's
/// address. The Model tile opens the model screen.
struct AppsView: View {
    @EnvironmentObject private var model: AppModel
    @State private var expanded: String?
    @State private var newBundleId = ""
    @State private var newName = ""
    @State private var search = ""
    @State private var showEndpoints = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "Apps", subtitle: "Jarvis works in an app through its screen, as you do. Some apps also offer quicker ways.",
                            identifier: "apps.title")
                UnsavedRulesNote()

                VStack(alignment: .leading, spacing: Theme.gap) {
                    WaysLegend()
                    VStack(spacing: 0) {
                        ForEach(Array(model.appAccess.enumerated()), id: \.element.id) { index, app in
                            if index > 0 { Divider().overlay(Theme.bezel).padding(.leading, 62) }
                            AppAccessRow(
                                app: app,
                                expanded: expanded == app.id,
                                level: Binding(
                                    get: { app.trust ?? .guarded },
                                    set: { model.setTrust($0, for: app.bundleId, name: app.name) }
                                )
                            ) {
                                withMotion(Theme.medium) { expanded = expanded == app.id ? nil : app.id }
                            }
                        }
                    }
                    .card()
                    Text("A new app starts as Guarded, and Jarvis asks the first time it works in one. It never opens a denied app, whatever the task says. A sign that is lit is a way Jarvis can use in that app.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textTertiary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                addApp

                OnceAllowedSection(all: OnceAllowed.all(in: model.memory))

                VStack(alignment: .leading, spacing: 10) {
                    SectionLabel(text: "Quicker ways")
                    NavigationLink {
                        ConnectionsView()
                    } label: {
                        NavRow(icon: .wayDirect, title: "Connections", detail: model.connectionsDetail)
                    }
                    .buttonStyle(.plain)
                    .card()
                    .accessibilityIdentifier("apps.connections")
                    Text("Calendar, reminders, contacts, alarms and more without the screen, and your own Shortcuts.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textTertiary)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.horizontal, 4)
                }
                VStack(alignment: .leading, spacing: Theme.gap) {
                    SectionLabel(text: "Runner and model")
                    Text("Jarvis needs two helpers: the runner reads and taps the screen, the model decides what to do.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                    AdaptiveStack(alignment: .top) {
                        ConnectionTile(title: "Runner", detail: "Reads and taps the screen", status: model.runnerStatus)
                            .accessibilityIdentifier("apps.runnerStatus")
                        NavigationLink {
                            ModelView()
                        } label: {
                            ConnectionTile(title: "Model", detail: modelDetail, status: model.modelStatus,
                                           isOnThisPhone: model.modelIsOnThisPhone, opens: true)
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("apps.modelStatus")
                    }
                    // How to start the runner, for as long as it is missing. It is found by
                    // itself when it comes up (`AppModel.watchRunner`).
                    if !model.runnerReadiness.isReady, model.runnerReadiness != .unknown {
                        Text(model.runnerReadiness.explanation)
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                            .accessibilityIdentifier("apps.runnerHelp")
                    }
                    Button {
                        Task { await model.checkConnections(byTouch: true) }
                    } label: {
                        Text("Check again")
                    }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("apps.check")
                    endpoints
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
    }

    private var modelDetail: String {
        model.launch.playground ? "Scripted demo model" : model.chosenModelName
    }

    private var endpoints: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Button {
                withMotion(Theme.medium) { showEndpoints.toggle() }
            } label: {
                HStack {
                    Text("Addresses").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    Spacer()
                    Image.decorative(showEndpoints ? .chevronDown : .chevronRight, size: Theme.iconStandard)
                        .foregroundStyle(Theme.textTertiary)
                }
                .frame(minHeight: Theme.minTarget)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(showEndpoints ? "open" : "closed")
            .accessibilityIdentifier("apps.endpointsToggle")
            if showEndpoints {
                // Jarvis runner: the typed tree from Jarvis's own runner (docs/JARVIS-RUNNER.md).
                // Text runner: every action on its screens asks first.
                FlowLayout(spacing: Theme.gapSmall) {
                    ForEach([(RunnerKind.jarvis, "Jarvis runner"), (.textRunner, "Text runner")], id: \.1) { kind, title in
                        ChoiceChip(title: title, selected: model.settings.runnerKind == kind, identifier: "apps.runnerKind.\(kind.rawValue)") {
                            model.settings.runnerKind = kind
                        }
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel("Runner")
                .accessibilityIdentifier("apps.runnerKind")
                AddressField(label: "Address of the runner", address: $model.settings.runnerBaseURL,
                             isInUse: model.settings.runnerKind == .textRunner, identifier: "apps.runnerURL")
            }
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 6)
        .card()
    }

    private var addApp: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Text("Add an app").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
            LabeledField(label: "Search by name", text: $search, identifier: "apps.search")
            let found = KnownApps.search(search)
            ForEach(found) { app in
                FoundApp(app: app) { search = "" }
            }
            if found.isEmpty, !search.trimmingCharacters(in: .whitespaces).isEmpty {
                Text("Jarvis knows no app of this name. You can add it by its ID.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("apps.searchNothing")
            }
            Text("Or by app ID").font(Theme.meta).foregroundStyle(Theme.textSecondary)
            LabeledField(label: "App ID, for example com.apple.Maps", text: $newBundleId, identifier: "apps.newBundleId")
            Text("When Jarvis asks about an app, the app's ID stands under the question.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
            LabeledField(label: "Name", text: $newName, identifier: "apps.newName")
            Button("Add as Guarded") {
                model.addApp(bundleId: newBundleId, name: newName)
                newBundleId = ""
                newName = ""
            }
            .buttonStyle(SecondaryButtonStyle())
            .disabled(newBundleId.trimmingCharacters(in: .whitespaces).isEmpty)
            .accessibilityIdentifier("apps.addApp")
        }
        .padding(Theme.gutter)
        .card()
    }
}

/// One catalog app the search found: its name, id and the level it is added at.
private struct FoundApp: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dynamicTypeSize) private var textSize
    var app: KnownApp
    /// It was added.
    var done: () -> Void

    var body: some View {
        let added = model.appDirectory.lists(app.bundleId)
        let level = app.suggestedTrust ?? .guarded
        TextAndTrailing {
            VStack(alignment: .leading, spacing: 2) {
                Text(app.name).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                // Whole, also when it takes two lines: the end tells one app of a maker from another.
                Text(app.bundleId).font(Theme.monoSmall).foregroundStyle(Theme.textTertiary)
            }
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityElement(children: .combine)
        } trailing: {
            Button(added ? "Added" : "Add as \(level.title)") {
                model.addApp(app)
                done()
            }
            .buttonStyle(SecondaryButtonStyle())
            // Under the name, at the accessibility sizes, it may be as wide as the card.
            .fixedSize(horizontal: !textSize.isAccessibilitySize, vertical: false)
            .disabled(added)
            .accessibilityLabel(added ? "\(app.name) added" : "Add \(app.name) as \(level.title)")
            .accessibilityIdentifier("apps.searchResult.\(app.bundleId)")
        }
    }
}

extension AppAccess.Way {
    var icon: JarvisIcon {
        switch self {
        case .screen: .wayScreen
        case .appActions: .wayAppActions
        case .direct: .wayDirect
        }
    }
}

/// The key above the list: Screen · App actions · Direct.
private struct WaysLegend: View {
    var body: some View {
        FlowLayout(spacing: Theme.gutter) {
            ForEach(AppAccess.Way.allCases, id: \.self) { way in
                HStack(spacing: 6) {
                    Image.decorative(way.icon, size: Theme.iconCompact)
                    Text(way.title)
                }
                .font(Theme.meta.weight(.semibold))
                .foregroundStyle(Theme.textSoft)
            }
        }
        .padding(.horizontal, 6)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Ways into an app: screen, app actions, direct")
        .accessibilityIdentifier("apps.legend")
    }
}

/// The three way icons of one app, lit when the way exists. One that does not is dim and
/// struck through, so the two differ by more than brightness.
private struct WaysIcons: View {
    var app: AppAccess

    var body: some View {
        HStack(spacing: 6) {
            ForEach(AppAccess.Way.allCases, id: \.self) { way in
                WayIcon(way: way, open: app.has(way))
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(app.waysDescription)
        .accessibilityIdentifier("apps.ways.\(app.bundleId)")
    }
}

private struct WayIcon: View {
    var way: AppAccess.Way
    var open: Bool

    var body: some View {
        Image.decorative(way.icon, size: Theme.iconCompact)
            .foregroundStyle(open ? Theme.textPrimary : Theme.textUnavailable)
            .overlay {
                if !open {
                    Rectangle()
                        .fill(Theme.textUnavailable)
                        .frame(height: 1.5)
                        .rotationEffect(.degrees(-45))
                }
            }
    }
}

/// A single-line text field with a label above it.
struct LabeledField: View {
    var label: String
    @Binding var text: String
    var identifier: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(Theme.meta).foregroundStyle(Theme.textSecondary).accessibilityHidden(true)
            TextField("", text: $text)
                .font(Theme.mono)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled(true)
                .fieldBox()
                .accessibilityLabel(label)
                .accessibilityIdentifier(identifier)
        }
    }
}

/// The address of a model server or a runner. While it is in use, what is typed counts with a
/// button: iOS asks for every change of it, each key would be one, and half of an address can be
/// another computer's.
struct AddressField: View {
    var label: String
    @Binding var address: String
    var isInUse: Bool
    var identifier: String
    /// What is to be said of the address that stands there.
    var warning: (String) -> String? = { _ in nil }
    /// Not in use yet.
    @State private var typed: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            LabeledField(label: label, text: Binding(get: { typed ?? address }, set: { if isInUse { typed = $0 } else { address = $0 } }),
                         identifier: identifier)
            if let warning = warning(typed ?? address) {
                Text(warning)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.warning)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("\(identifier).warning")
            }
            if let typed, typed != address {
                Button("Use this address") { address = typed }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("\(identifier).use")
            }
        }
        .onChange(of: address) { typed = nil }
    }
}

/// Runner / Model status: dot + words (never colour alone).
private struct ConnectionTile: View {
    var title: String
    var detail: String
    var status: ConnectionStatus
    /// There is no connection to speak of: it is ready or it is not.
    var isOnThisPhone = false
    /// A touch opens its screen.
    var opens = false

    private var word: String {
        switch status {
        case .unknown: "Not checked"
        case .reachable: isOnThisPhone ? "Ready" : "Connected"
        case .unreachable: isOnThisPhone ? "Not ready" : "Not reachable"
        }
    }

    private var color: Color {
        switch status {
        case .unknown: Theme.textTertiary
        case .reachable: Theme.connected
        case .unreachable: Theme.error
        }
    }

    private var explanation: String {
        switch status {
        case .unknown: detail
        case .reachable(let s), .unreachable(let s): s
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(title).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                Spacer(minLength: 0)
                if opens { Image.decorative(.chevronRight, size: Theme.iconCompact).foregroundStyle(Theme.textTertiary) }
            }
            HStack(spacing: 6) {
                StatusDot(color: color)
                Text(word).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
            }
            Text(explanation)
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(14)
        .frame(maxWidth: .infinity, minHeight: 110, alignment: .topLeading)
        .card()
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// What the owner allowed once, each with the way back. Not there before the first time.
private struct OnceAllowedSection: View {
    @EnvironmentObject private var model: AppModel
    var all: [OnceAllowed]
    /// All are shown, not only the first ones.
    @State private var showsAll = false
    @State private var problem: String?
    /// Shown at first: a few lines, so what comes below is not far away.
    private static let first = 6

    var body: some View {
        if !all.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                SectionLabel(text: "Allowed once")
                Text(OnceAllowed.note)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 4)
                VStack(spacing: 0) {
                    ForEach(showsAll ? all : Array(all.prefix(Self.first))) { allowed in
                        if allowed != all.first { Divider().overlay(Theme.bezel) }
                        row(allowed)
                    }
                }
                .card()
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("apps.once")
                if !showsAll, all.count > Self.first {
                    Button("Show all \(all.count)") { showsAll = true }
                        .buttonStyle(SecondaryButtonStyle())
                        .accessibilityIdentifier("apps.once.all")
                }
                if let problem {
                    Text(problem)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.errorText)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }

    private func row(_ allowed: OnceAllowed) -> some View {
        let title = allowed.title(appName: model.name(ofApp:))
        return TextAndTrailing {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(Theme.body).foregroundStyle(Theme.textPrimary)
                Text(allowed.detail).font(Theme.meta).foregroundStyle(Theme.textSecondary)
            }
            .fixedSize(horizontal: false, vertical: true)
        } trailing: {
            Button("Ask again") { Task { problem = await model.askAgain(about: allowed) } }
                .buttonStyle(.plain)
                .font(Theme.meta.weight(.semibold))
                .foregroundStyle(Theme.textSoft)
                .frame(minHeight: Theme.minTarget)
                .contentShape(Rectangle())
                .accessibilityLabel("Ask again: \(title)")
                .accessibilityIdentifier("apps.once.\(allowed.id)")
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 6)
    }
}

/// One app: letter tile, name and trust level, its ID and the ways in; expanded: the four levels,
/// what the chosen one means, and what each way in is for this app.
private struct AppAccessRow: View {
    var app: AppAccess
    var expanded: Bool
    @Binding var level: TrustLevelOption
    var toggle: () -> Void
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Button(action: toggle) {
                HStack(spacing: Theme.gap) {
                    Text(String(app.name.prefix(1)).uppercased())
                        .font(Theme.rowTitle)
                        .foregroundStyle(Theme.textSoft)
                        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                        .frame(width: Theme.rowTile, height: Theme.rowTile)
                        .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement))
                        .accessibilityHidden(true)
                    // Two lines, so that on a small phone neither the name, the ID nor the level
                    // is broken in the middle.
                    VStack(alignment: .leading, spacing: 4) {
                        TextAndTrailing {
                            Text(app.name).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                        } trailing: {
                            TrustPill(level: app.deniedByCore ? .denied : (app.trust ?? .guarded)).layoutPriority(1)
                        }
                        TextAndTrailing {
                            Text(app.bundleId)
                                .font(Theme.monoSmall)
                                .foregroundStyle(Theme.textTertiary)
                                .lineLimit(textSize.isAccessibilitySize ? nil : 1)
                                .truncationMode(.middle)
                        } trailing: {
                            WaysIcons(app: app)
                        }
                    }
                    .multilineTextAlignment(.leading)
                }
                .padding(.vertical, 6)
                .frame(minHeight: 58)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(expanded ? "open" : "closed")
            .accessibilityIdentifier("apps.row.\(app.bundleId)")
            if expanded {
                if app.deniedByCore {
                    // No levels to choose from: none would change anything.
                    Text("Jarvis never opens \(app.name). This is built in and cannot be changed here.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.errorText)
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    // Chips on as many lines as they need: a segmented control cuts "Step by
                    // step" off on a small phone, and does not follow the text size.
                    FlowLayout(spacing: 6) {
                        ForEach(TrustLevelOption.allCases) { option in
                            ChoiceChip(title: option.title, selected: level == option,
                                       identifier: "apps.trust.\(app.bundleId).\(option.rawValue)") { level = option }
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel("Trust level for \(app.name)")
                    .accessibilityIdentifier("apps.trust.\(app.bundleId)")
                    Text(app.trust == nil
                         ? "Guarded for now, and Jarvis asks the first time it works in \(app.name)."
                         : level.explanation(app: app.name))
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                VStack(alignment: .leading, spacing: 6) {
                    wayLine(.screen, app.screen ? "Reads and taps the screen." : "Closed: the app is denied.")
                    wayLine(.appActions, app.words(for: .appActions))
                    wayLine(.direct, app.words(for: .direct))
                }
                .padding(Theme.gap)
                .frame(maxWidth: .infinity, alignment: .leading)
                .card(fill: Theme.well, radius: Theme.radiusElement)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("apps.waysDetail.\(app.bundleId)")
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 4)
        .padding(.bottom, expanded ? 10 : 0)
    }

    private func wayLine(_ way: AppAccess.Way, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Theme.gapSmall) {
            // The three texts begin at one line.
            WayIcon(way: way, open: app.has(way)).frame(minWidth: Theme.iconProminent)
            AdaptiveStack(alignment: .firstTextBaseline, spacing: Theme.gapSmall) {
                Text(way.title).font(Theme.meta.weight(.semibold)).foregroundStyle(Theme.textSoft)
                Text(text).font(Theme.meta).foregroundStyle(Theme.textSecondary).fixedSize(horizontal: false, vertical: true)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// Trusted = white pill, Guarded = grey, Step by step = yellow tint, Denied = red tint + icon.
struct TrustPill: View {
    var level: TrustLevelOption

    var body: some View {
        switch level {
        case .trusted:
            Chip(text: level.title, foreground: Theme.primaryText, fill: Theme.primaryFill)
        case .guarded:
            Chip(text: level.title, foreground: Theme.textSoft, fill: Theme.raisedHigh)
        case .stepByStep:
            Chip(text: level.title, foreground: Theme.warning, fill: Theme.warningFill)
        case .denied:
            Chip(text: level.title, icon: .denied, foreground: Theme.errorText, fill: Theme.errorFill)
        }
    }
}
