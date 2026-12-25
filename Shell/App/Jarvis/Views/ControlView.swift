import SwiftUI
import JarvisKit

/// Control: remote control, Activity and Away mode, then the rules Jarvis works inside
/// (how careful, what it always asks before, what it never does, hard limits).
struct ControlView: View {
    @EnvironmentObject private var model: AppModel

    /// The "Always ask before" switches; "Paying or buying" covers two categories.
    private let askRows: [(title: String, icon: JarvisIcon, categories: [RiskCategoryOption], id: String)] = [
        ("Sending a message", .ask, [.sendMessage], "sendMessage"),
        ("Paying or buying", .shield, [.payment, .purchase], "payment"),
        ("Deleting something", .trash, [.delete], "delete"),
        ("Changing a system setting", .rules, [.systemSetting], "systemSetting"),
        ("Placing a call", .runner, [.call], "call"),
    ]

    private var remoteDetail: String {
        guard model.settings.remoteControlEnabled else { return "Off" }
        let n = model.remoteDevices.count
        return n == 0 ? "On, no devices" : "On · \(n) \(n == 1 ? "device" : "devices")"
    }

    /// Categories the owner may forbid outright.
    private let denyRows: [RiskCategoryOption] = [.payment, .purchase, .publicPost, .accountChange]

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    ScreenTitle(title: "Control", subtitle: "What Jarvis may do. Only you can change it.",
                                identifier: "control.title")
                    UnsavedRulesNote()

                    if let warning = model.notificationAccess.warning {
                        // Same look as the rules problem on Ask.
                        Label {
                            Text(warning).font(Theme.meta)
                        } icon: {
                            Image.decorative(.warning, size: Theme.iconStandard)
                        }
                        .foregroundStyle(Theme.textPrimary)
                        .padding(Theme.gap)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .card(fill: Theme.warningFill, radius: Theme.radiusElement)
                        .accessibilityIdentifier("control.notificationsOff")
                    }

                    VStack(spacing: 0) {
                        NavigationLink {
                            RemoteControlView()
                        } label: {
                            NavRow(icon: .remote, title: "Remote control", detail: remoteDetail)
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("control.remote")
                        RowDivider()
                        NavigationLink {
                            ActivityView()
                        } label: {
                            NavRow(icon: .history, title: "Activity", detail: "What Jarvis did")
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("control.activity")
                        RowDivider()
                        NavigationLink {
                            PhoneTestView()
                        } label: {
                            NavRow(icon: .phoneTest, title: "Phone test", detail: "What this iPhone can do")
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("control.phoneTest")
                        if model.launch.showsPlayground {
                            // The Playground tab takes the Workflows slot in QA builds.
                            RowDivider()
                            NavigationLink {
                                WorkflowsView(pushed: true)
                            } label: {
                                NavRow(icon: .workflows, title: "Workflows", detail: nil)
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("control.workflows")
                        }
                        RowDivider()
                        NavigationLink {
                            ModelView()
                        } label: {
                            NavRow(icon: .onDeviceModel, title: "On-device model", detail: model.chosenModelName)
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("control.model")
                        RowDivider()
                        NavigationLink {
                            ConnectionsView()
                        } label: {
                            NavRow(icon: .wayDirect, title: "Connections", detail: model.connectionsDetail)
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("control.connections")
                        RowDivider()
                        NavigationLink {
                            SetupView()
                        } label: {
                            NavRow(icon: .setup, title: "Setup", detail: model.setup.shortSummary.text)
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("control.setup")
                        RowDivider()
                        NavigationLink {
                            BackupView()
                        } label: {
                            NavRow(icon: .backup, title: "Backup", detail: "Make one, restore one")
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("control.backup")
                        RowDivider()
                        Button {
                            model.requestAway()
                        } label: {
                            NavRow(icon: .away, title: "Away mode", detail: "Dark, but unlocked")
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("control.away")
                    }
                    .card()

                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: "Away mode")
                        ProximityRow(identifier: "control.away.proximity").card()
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: "Live view")
                        SwitchRow(title: "Show the real screen in Live view", icon: .wayScreen, isOn: Binding(
                            get: { model.settings.liveViewScreenshots },
                            set: { model.setLiveViewScreenshots($0) }
                        ), identifier: "control.liveView.realScreen")
                        .card()
                        Text("The pictures are never saved. When this is off, you see a drawing of the screen.")
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.horizontal, 4)
                            .accessibilityIdentifier("control.liveView.footnote")
                        if ModelBackendFactory.modelReadsPictures {
                            SwitchRow(title: "Show the real screen when Jarvis asks", icon: .wayScreen, isOn: Binding(
                                get: { model.settings.approvalScreenshots },
                                set: { model.setApprovalScreenshots($0) }
                            ), identifier: "control.approval.realScreen")
                            .card()
                            Text("When Jarvis asks for your OK, it shows the screen it looked at and marks what it will tap. The picture is gone once you have answered. When this is off, you see a drawing of the screen.")
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textSecondary)
                                .fixedSize(horizontal: false, vertical: true)
                                .padding(.horizontal, 4)
                                .accessibilityIdentifier("control.approval.footnote")
                        }
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: "Voice")
                        VStack(spacing: 0) {
                            SwitchRow(title: "Listen for \u{201C}Hey Jarvis\u{201D}", icon: .microphone, isOn: Binding(
                                get: { model.settings.voiceWakeWord },
                                set: { model.setVoiceWakeWord($0) }
                            ), identifier: "voice.wakeWord")
                            ListeningRow()
                            if model.settings.voiceWakeWord {
                                Divider().overlay(Theme.bezel)
                                SwitchRow(title: "Listen while I use other apps", icon: .microphone, isOn: Binding(
                                    get: { model.settings.voiceListenInBackground },
                                    set: { model.setVoiceListenInBackground($0) }
                                ), identifier: "voice.listenInBackground")
                            }
                            Divider().overlay(Theme.bezel)
                            TextAndTrailing {
                                Text("Read answers aloud").font(Theme.body).foregroundStyle(Theme.textPrimary)
                            } trailing: {
                                // A menu with a face of its own: iOS's is 34 points high, too low for a
                                // finger.
                                Menu {
                                    Picker("Read answers aloud", selection: Binding(
                                        get: { model.settings.voiceSpeakAnswers },
                                        set: { model.setVoiceSpeakAnswers($0) }
                                    )) {
                                        ForEach(SpeakAnswersOption.allCases) { option in
                                            Text(option.title).tag(option)
                                        }
                                    }
                                } label: {
                                    HStack(spacing: 6) {
                                        Text(model.settings.voiceSpeakAnswers.title).font(Theme.body)
                                        Image.decorative(.choose, size: Theme.iconCompact)
                                    }
                                    .foregroundStyle(Theme.textPrimary)
                                    .frame(minWidth: Theme.minTarget, minHeight: Theme.minTarget)
                                    .contentShape([.interaction, .accessibility], Rectangle())
                                }
                                .accessibilityLabel("Read answers aloud")
                                .accessibilityValue(model.settings.voiceSpeakAnswers.title)
                                .accessibilityIdentifier("voice.speakAnswers")
                            }
                            .padding(.horizontal, Theme.gutter)
                            .frame(minHeight: 52)
                        }
                        .card()
                        if model.settings.voiceWakeWord {
                            Text("Listening while you use other apps uses more battery, and iOS shows the orange dot the whole time. Locking the phone ends it until you open Jarvis again. A phone call or another app can end it too; then Jarvis sends you a notification.")
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textSecondary)
                                .fixedSize(horizontal: false, vertical: true)
                                .padding(.horizontal, 4)
                                .accessibilityIdentifier("voice.background.footnote")
                        }
                        Text((model.settings.voice.listensBehindOtherApps ? "" : "Jarvis only listens while it is open in front of you. ")
                            + "A video or another person can also say \u{201C}Hey Jarvis\u{201D}, so a task started by voice asks before it types anything, before every Shortcut, and also where you have switched a question off. Only a tap can approve. A locked phone never reads answers aloud. Siri keeps to this setting too.")
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.horizontal, 4)
                            .accessibilityIdentifier("voice.footnote")
                    }

                    BackgroundSection()
                    VStack(alignment: .leading, spacing: 8) {
                        SectionLabel(text: "How careful")
                        AdaptiveStack(spacing: 2) {
                            ForEach(PolicyModeOption.allCases) { mode in
                                ModeSegment(mode: mode, selected: model.settings.policyMode == mode) {
                                    withMotion(Theme.fast) { model.settings.policyMode = mode }
                                }
                            }
                        }
                        .padding(3)
                        .card(radius: Theme.radiusButton)
                        Text(model.settings.policyMode.explanation)
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                            .padding(.horizontal, 4)
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: "Always ask before")
                        VStack(spacing: 0) {
                            ForEach(Array(askRows.enumerated()), id: \.offset) { index, row in
                                if index > 0 { Divider().overlay(Theme.bezel) }
                                let isFixed = row.categories.contains { model.settings.isAlwaysAsked($0) }
                                SwitchRow(title: row.title, icon: row.icon, isOn: Binding(
                                    get: { isFixed || row.categories.allSatisfy { model.settings.asksBefore($0) } },
                                    set: { on in row.categories.forEach { model.settings.setAsksBefore($0, on) } }
                                ), identifier: "rules.ask.\(row.id)")
                                .disabled(isFixed)
                            }
                            Divider().overlay(Theme.bezel)
                            SwitchRow(title: "Face ID before payments, purchases and account changes", icon: .lock,
                                      isOn: $model.settings.ownerCheckBeforePaying, identifier: "rules.ownerCheck")
                        }
                        .card()
                        Text(model.settings.ownerCheckBeforePaying && !model.ownerCheck.canAsk
                            ? "This iPhone has no passcode, so iOS has nothing to check: Approve counts at once."
                            : "When you approve one of these, iOS first asks for Face ID, Touch ID or your passcode. Jarvis hears only yes or no.")
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.horizontal, 4)
                            .accessibilityIdentifier("rules.ownerCheck.footnote")
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: "Never do")
                        VStack(spacing: 0) {
                            ForEach(Array(denyRows.enumerated()), id: \.offset) { index, category in
                                if index > 0 { Divider().overlay(Theme.bezel) }
                                SwitchRow(title: category.title, icon: nil, isOn: Binding(
                                    get: { model.settings.denyCategories.contains(category) },
                                    set: { on in
                                        model.settings.denyCategories.removeAll { $0 == category }
                                        if on { model.settings.denyCategories.append(category) }
                                    }
                                ), identifier: "rules.deny.\(category.rawValue)")
                            }
                        }
                        .card()
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: "Hard limits")
                        VStack(spacing: 0) {
                            TextAndTrailing {
                                Text("Enter passwords").font(Theme.body).foregroundStyle(Theme.textPrimary)
                            } trailing: {
                                Label {
                                    Text("Never")
                                } icon: {
                                    Image.decorative(.lock, size: Theme.iconCompact)
                                }
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textTertiary)
                            }
                            .padding(.horizontal, Theme.gutter)
                            .padding(.vertical, 10)
                            .frame(minHeight: 52)
                            .accessibilityElement(children: .combine)
                            .accessibilityIdentifier("rules.noPasswords")
                            Divider().overlay(Theme.bezel)
                            SwitchRow(title: "Ask the first time in an app", icon: nil, isOn: $model.settings.firstUseApproval,
                                      identifier: "rules.firstUse")
                            Divider().overlay(Theme.bezel)
                            StepperRow(title: "Stop a task after", value: $model.settings.maxSteps, range: 5...200, step: 5,
                                       unit: "steps", identifier: "rules.maxSteps")
                            Divider().overlay(Theme.bezel)
                            StepperRow(title: "Stop a task after", value: $model.settings.maxMinutes, range: 1...60, step: 1,
                                       unit: "minutes", identifier: "rules.maxMinutes")
                            Divider().overlay(Theme.bezel)
                            StepperRow(title: "Wait for you to unlock", value: $model.settings.maxLockedWaitMinutes,
                                       range: 1...240, step: 5, unit: "minutes", identifier: "rules.maxLockedWait")
                        }
                        .card()
                    }

                    NavigationLink {
                        AboutView()
                    } label: {
                        NavRow(icon: .info, title: "About", detail: "Version, licences")
                    }
                    .buttonStyle(.plain)
                    .card()
                    .accessibilityIdentifier("control.about")
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 24)
            }
            .screenBackground()
            .toolbar(.hidden, for: .navigationBar)
        }
    }
}

/// A row that opens something: icon tile, title, optional detail, chevron.
struct NavRow: View {
    var icon: JarvisIcon
    var title: String
    var detail: String?

    var body: some View {
        HStack(spacing: Theme.gap) {
            Image.decorative(icon, size: Theme.iconStandard)
                // The tile keeps its size, and a wide symbol (a computer and a phone) would grow
                // out of it.
                .dynamicTypeSize(...DynamicTypeSize.xLarge)
                .foregroundStyle(Theme.textSoft)
                .frame(width: Theme.rowTile, height: Theme.rowTile)
                .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement))
            // The detail goes under the title where the two do not fit side by side: on a
            // small phone, or with larger text.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: Theme.gapSmall) {
                    Text(title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    Spacer(minLength: 8)
                    if let detail { Text(detail).font(Theme.meta).foregroundStyle(Theme.textSecondary) }
                }
                .lineLimit(1)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    if let detail { Text(detail).font(Theme.meta).foregroundStyle(Theme.textSecondary) }
                }
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .multilineTextAlignment(.leading)
            Image.decorative(.chevronRight, size: Theme.iconCompact)
                .foregroundStyle(Theme.textTertiary)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(minHeight: 60)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// The hairline between rows of a card, inset past the icon tile.
struct RowDivider: View {
    var body: some View {
        Divider().overlay(Theme.bezel).padding(.leading, 62)
    }
}

/// One half of the "How careful" control: white when selected.
private struct ModeSegment: View {
    var mode: PolicyModeOption
    var selected: Bool
    var select: () -> Void

    var body: some View {
        Button(action: select) {
            Text(mode.title)
                .font(Theme.body.weight(.semibold))
                .foregroundStyle(selected ? Theme.primaryText : Theme.textSecondary)
                .frame(maxWidth: .infinity, minHeight: 46)
                .background(
                    RoundedRectangle(cornerRadius: Theme.radiusButton - 3, style: .continuous)
                        .fill(selected ? Theme.primaryFill : Color.clear)
                )
                .contentShape(RoundedRectangle(cornerRadius: Theme.radiusButton - 3, style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier("rules.mode.\(mode.rawValue)")
    }
}

/// What is seen of a run outside Jarvis, and what it costs that Jarvis works there.
private struct BackgroundSection: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "While Jarvis works")
            VStack(spacing: 0) {
                SwitchRow(title: "Show tasks on the lock screen", icon: .runner, isOn: $model.settings.liveActivity,
                          identifier: "background.liveActivity")
                Divider().overlay(Theme.bezel)
                SwitchRow(title: "Show the app\u{2019}s name on the lock screen", icon: nil,
                          isOn: $model.settings.liveActivityAppName, identifier: "background.appName")
                    .disabled(!model.settings.liveActivity)
            }
            .card()
            footnote("The lock screen shows that a task runs, since when, and a Stop button, never what the task is about.",
                     "background.activity.footnote")
            footnote("While a task runs Jarvis plays silence, because iOS stops an app in the background that makes no sound; the iPhone does not sleep meanwhile, which uses battery, so connect the charger for a long task.",
                     "background.audio.footnote")
        }
    }

    private func footnote(_ text: String, _ identifier: String) -> some View {
        Text(text)
            .font(Theme.meta)
            .foregroundStyle(Theme.textSecondary)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 4)
            .accessibilityIdentifier(identifier)
    }
}

private struct SwitchRow: View {
    var title: String
    var icon: JarvisIcon?
    @Binding var isOn: Bool
    var identifier: String

    var body: some View {
        Toggle(isOn: $isOn) {
            HStack(spacing: Theme.gap) {
                if let icon {
                    Image.decorative(icon, size: Theme.iconStandard)
                        .foregroundStyle(Theme.textSecondary)
                        .frame(minWidth: Theme.iconColumn)
                }
                Text(title).font(Theme.body).foregroundStyle(Theme.textPrimary)
            }
        }
        .tint(Theme.connected)
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 8)
        .frame(minHeight: 52)
        .accessibilityIdentifier(identifier)
    }
}

/// Whether "Hey Jarvis" is heard now, and why not. "Try it" shows that it is, and starts nothing.
private struct ListeningRow: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        TextAndTrailing {
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: Theme.gapSmall) {
                    StatusDot(color: model.voiceListening.hears ? Theme.connected : Theme.textTertiary)
                    Text(model.voiceListening.text).foregroundStyle(Theme.textSecondary)
                }
                if let line = model.voiceTrial?.line(beside: model.voiceListening) {
                    Text(line).fontWeight(.semibold).foregroundStyle(Theme.textPrimary)
                }
            }
            .font(Theme.meta)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("voice.listening")
        } trailing: {
            if model.voiceTrial?.isOn == true {
                button("Done", "voice.try.done") { model.tryWakeWord(false) }
            } else if model.settings.voiceWakeWord {
                button("Try it", "voice.try") { model.tryWakeWord(true) }.disabled(!model.voiceCanTry)
            }
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.bottom, 8)
        .onChange(of: model.voiceTrial?.announcement) { _, words in if let words { announce(words) } }
        // The owner has left the page: "Hey Jarvis" means what it says again.
        .onDisappear { if model.voiceTrial != nil { model.tryWakeWord(false) } }
    }

    private func button(_ title: String, _ identifier: String, _ action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .buttonStyle(.plain)
            .font(Theme.meta.weight(.semibold))
            .foregroundStyle(Theme.textSoft)
            .frame(minWidth: Theme.minTarget, minHeight: Theme.minTarget)
            .contentShape(Rectangle())
            .accessibilityIdentifier(identifier)
    }
}

private struct StepperRow: View {
    var title: String
    @Binding var value: Int
    var range: ClosedRange<Int>
    var step: Int
    var unit: String
    var identifier: String

    var body: some View {
        Stepper(value: $value, in: range, step: step) {
            TextAndTrailing {
                Text(title).font(Theme.body).foregroundStyle(Theme.textPrimary)
            } trailing: {
                Text("\(value) \(unit)").font(Theme.meta).foregroundStyle(Theme.textSoft)
            }
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 8)
        .frame(minHeight: 52)
        .accessibilityIdentifier(identifier)
    }
}
