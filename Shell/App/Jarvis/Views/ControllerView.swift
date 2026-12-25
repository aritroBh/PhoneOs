import SwiftUI
import JarvisCore
import JarvisKit

/// "Control another phone": this device as the controller of another iPhone that runs
/// Jarvis (`RemoteControllerModel` in JarvisKit). Pairing (a phone found on this Wi-Fi or its
/// address, and the code that phone shows, scanned or typed), the connection, a task composer,
/// that phone's skills and workflows (with a form for what a skill asks for), Stop, the status
/// timeline, the approval card for questions that phone lets this device answer
/// (text only, never a picture; "Answer on the phone" otherwise) and its Live view (wireframes,
/// cursor, captions) when that phone allows "Watch the screen layout". That phone decides
/// everything; this screen shows only what it sent and says what it does not share. Pushed from
/// Remote control.
struct ControllerView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.scenePhase) private var scenePhase
    @StateObject private var browser = RemotePhoneBrowser()
    @State private var host = ""
    @State private var port = ""
    @State private var code = ""
    /// The name this device gives the phone (filled from the device when the screen appears).
    @State private var deviceName = ""
    @State private var task = ""
    @State private var working = false
    @State private var error: String?
    @State private var confirmingForget = false
    @State private var scanning: ScanRequest?
    @FocusState private var composerFocused: Bool

    private var state: RemoteControllerModel.State { model.controllerState }

    /// The camera is open for a code: of the phone that was tapped, or (`nil`) for the code field.
    private struct ScanRequest: Identifiable {
        let id = UUID()
        var phone: RemotePhoneAddress?
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "Control another phone",
                            subtitle: "Start and watch tasks on another iPhone that runs Jarvis. That phone stays in charge.",
                            identifier: "controller.title")
                statusCard
                if let message = error ?? state.lastError {
                    InlineError(text: message, identifier: "controller.error")
                }
                if !state.isPaired {
                    pairingCard
                } else {
                    if state.isConnected {
                        if let question = state.question {
                            // A new card for each question: it starts unanswered and unread.
                            QuestionCard(question: question, error: $error).id(question.requestId)
                        }
                        taskCard
                        // Nothing of it can start while something runs there.
                        if let catalog = state.catalog, !state.hasTask { catalogSection(catalog) }
                        liveSection
                    } else if state.offersNewAddress {
                        addressCard
                    }
                    entriesSection
                    connectionButtons
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            model.controllerActivate()
            if deviceName.isEmpty { deviceName = model.controllerDefaultDeviceName }
            if !model.launch.playground && !state.isPaired { browser.start() }
            takeBackTask()
        }
        .onDisappear { browser.stop() }
        .onChange(of: state.isPaired) { _, paired in
            // After Forget the pairing card is back, and with it the list of phones.
            if paired { browser.stop() } else if !model.launch.playground { browser.start() }
        }
        .onChange(of: scenePhase) { _, phase in
            // iOS ends the search while Jarvis is away. The owner may also come back from
            // Settings, where the local network was just allowed.
            switch phase {
            case .background: browser.stop()
            case .active where !state.isPaired && !model.launch.playground: browser.start()
            default: break
            }
        }
        .onChange(of: state.returnedTask) { _, _ in takeBackTask() }
        .onChange(of: state.offersNewAddress, initial: true) { _, offered in
            // Often only a part of it has changed: the owner corrects what was there.
            guard offered, host.isEmpty, case .host(let known, let knownPort)? = state.address, !known.contains(":") else { return }
            host = known
            port = String(knownPort)
        }
        .sheet(item: $scanning) { request in
            PairingScanSheet { scanned in
                if let phone = request.phone { pair(phone, code: scanned) } else { code = scanned.reveal() }
            }
            .runBehindSheet()
            .environmentObject(model)
            .preferredColorScheme(.dark)
        }
        .sheet(item: Binding(get: { state.form }, set: { if $0 == nil { model.controllerCloseForm() } })) { form in
            RemoteSkillForm(opened: form)
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
        .alert("Forget this phone?", isPresented: $confirmingForget) {
            Button("Forget", role: .destructive) { model.controllerForget() }
                .accessibilityIdentifier("controller.confirmForget")
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("This device can then no longer reach that phone. To control it again you have to pair again. Remove this device on that phone too.")
        }
    }

    // MARK: Status

    private var statusColor: Color {
        switch state.phase {
        case .notPaired: return Theme.textTertiary
        case .pairing, .connecting: return Theme.warning
        case .disconnected(let d): return d.retrying ? Theme.warning : Theme.error
        case .connected: break
        }
        if state.awaitingConfirmation != nil || state.checkUnverified || state.question != nil { return Theme.warning }
        switch state.activity {
        case .running: return Theme.tally
        case .ended(let e): return e.status == .success ? Theme.connected : Theme.error
        default: return Theme.connected
        }
    }

    private var statusCard: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            HStack(spacing: Theme.gapSmall) {
                StatusDot(color: statusColor, pulsing: state.isBusy || state.phase == .pairing)
                Text(state.statusTitle)
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.textPrimary)
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("controller.status")
            if state.isPaired {
                Text([state.phoneName, state.address?.description].compactMap { $0 }.joined(separator: " \u{00B7} "))
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .accessibilityIdentifier("controller.phone")
            }
            if let prompt = state.confirmationPrompt, state.isPaired {
                Text(prompt)
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.warning)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("controller.confirmCheck")
                Text("That phone shows this device under Waiting for your confirmation. Confirm it there only if the numbers are the same. If they are not, or there are none, remove it there and tap Forget here.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("controller.confirmNote")
            } else if let reminder = state.checkReminder, let check = state.pairingCheck {
                // Being let in is not proof that the phone's owner confirmed THIS device (a
                // fake phone that saw the code lets it in at once): the numbers stay until
                // the owner says they matched.
                Text(check)
                    .font(Theme.checkNumbers)
                    .foregroundStyle(Theme.warning)
                    .lineLimit(1)
                    .minimumScaleFactor(0.5)
                    .accessibilityLabel(check)
                    .accessibilityIdentifier("controller.check")
                Text(reminder)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("controller.checkReminder")
                Button("The numbers matched") { model.controllerCheckMatched() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("controller.checkMatched")
            }
            if case .disconnected(let d) = state.phase {
                Text(d.reason.text)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("controller.disconnectReason")
                if d.reason == .networkRefused { openSettings }
            }
            if case .ended(let e) = state.activity, state.isConnected, state.question == nil {
                Text(e.summary)
                    .font(Theme.body)
                    .foregroundStyle(Theme.textSoft)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("controller.outcome")
            } else if let progress = state.progress, state.isBusy {
                ProgressLines(progress: progress)
            }
            if let note = state.sharingNote, state.isConnected {
                Text(note)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("controller.sharingNote")
            }
            if let note = state.stopNote {
                Label {
                    Text(note).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image.decorative(.warningOutline, size: Theme.iconCompact)
                }
                .foregroundStyle(Theme.warning)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("controller.stopNote")
            }
            if let refusal = state.lastRefusal {
                Label {
                    Text(refusal).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image.decorative(.denied, size: Theme.iconCompact)
                }
                .foregroundStyle(Theme.warning)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("controller.refusal")
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }

    private var openSettings: some View {
        Button("Open Settings") { model.openPhoneSettings() }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("controller.openSettings")
    }

    // MARK: Pairing

    private var pairingCard: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Text("On the other phone, open Control, then Remote control. Turn it on and tap Pair a device. Then tap that phone here and scan the code it shows. If it is not listed here, type its address and the code.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
            if browser.isRefused {
                InlineError(text: LocalNetwork.refusedText, identifier: "controller.networkRefused")
                openSettings
            }
            if !found.isEmpty {
                SectionLabel(text: "On this Wi-Fi")
                VStack(spacing: 0) {
                    ForEach(Array(found.enumerated()), id: \.element) { index, phone in
                        if index > 0 { Divider().overlay(Theme.bezel) }
                        foundRow(phone).accessibilityIdentifier("controller.found.\(index)")
                    }
                }
                .card(fill: Theme.raised, radius: Theme.radiusElement)
            }
            addressFields
            codeField
            Button {
                scanning = ScanRequest()
            } label: {
                Label {
                    Text("Scan the code")
                } icon: {
                    Image.decorative(.qrCode, size: Theme.iconStandard)
                }
            }
            .buttonStyle(SecondaryButtonStyle())
            .disabled(working)
            .accessibilityIdentifier("controller.scan")
            field("This device's name", text: $deviceName, prompt: "Work iPad", identifier: "controller.deviceName",
                  capitalization: .words)
            Text("The code works once, for 5 minutes. Then the other phone shows this device's name and six digits. Compare them and confirm it there.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
            Button {
                Task {
                    working = true
                    error = await model.controllerPair(code: code, host: host, port: port, name: deviceName)
                    forgetCode()
                    working = false
                }
            } label: {
                Text(working ? "Pairing\u{2026}" : "Pair")
            }
            .buttonStyle(PrimaryButtonStyle())
            .disabled(working || !hasCode || !hasAddress)
            .accessibilityIdentifier("controller.pair")
            if !working, let missing = PairingForm.missing(hasCode: hasCode, hasAddress: hasAddress, listed: !found.isEmpty) {
                Text(missing)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("controller.pair.note")
            }
            if model.launch.playground {
                Button("Pair with this phone (QA)") {
                    Task {
                        working = true
                        error = await model.controllerPairWithThisPhoneForQA(name: deviceName)
                        working = false
                    }
                }
                .buttonStyle(SecondaryButtonStyle())
                .disabled(working)
                .accessibilityIdentifier("controller.qa.pairHere")
            }
        }
        .padding(Theme.gutter)
        .card()
    }

    private var hasCode: Bool { !code.trimmingCharacters(in: .whitespaces).isEmpty }
    private var hasAddress: Bool { !host.isEmpty && !port.isEmpty }

    /// The other phones on this Wi-Fi. The playground has no network and one phone: itself.
    private var found: [RemotePhoneAddress] {
        if model.launch.playground { return [.inProcess] }
        return RemoteAnnouncement.others(browser.found, own: model.remote.announcedMark).map { .service(name: $0) }
    }

    /// A phone that was found. `FoundPhoneRow` says what it needs; without a code a touch opens the
    /// camera for it.
    private func foundRow(_ phone: RemotePhoneAddress) -> some View {
        let row = FoundPhoneRow(phone, hasCode: hasCode, state: state)
        let name = if case .service(let name) = phone { name } else { "This phone (QA)" }
        return Button {
            if row == .scan { scanning = ScanRequest(phone: phone) } else { pair(phone, code: Redacted(code)) }
        } label: {
            HStack(spacing: Theme.gap) {
                Image.decorative(.runner, size: Theme.iconStandard).foregroundStyle(Theme.textSoft)
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).font(Theme.body).foregroundStyle(Theme.textPrimary)
                    Text(row.detail).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                }
                .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
                if let action = row.action {
                    Text(action).font(Theme.meta.weight(.semibold)).foregroundStyle(Theme.textSoft)
                }
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.vertical, 8)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(working || !row.isEnabled)
    }

    private func pair(_ address: RemotePhoneAddress, code: Redacted<String>) {
        Task {
            working = true
            error = await model.controllerPair(code: code, address: address, name: deviceName)
            forgetCode()
            working = false
        }
    }

    /// A code works once. One that did not stays: to be corrected, or for the phone that shows it.
    private func forgetCode() {
        if error == nil { code = "" }
    }

    /// The pairing code: kept out of the accessibility value (VoiceOver and UI tests see
    /// only its label), redacted in screenshots of a locked screen, offered as a one-time
    /// code, never autocorrected or capitalised by the keyboard.
    private var codeField: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Pairing code").font(Theme.meta.weight(.semibold)).foregroundStyle(Theme.textSecondary).accessibilityHidden(true)
            TextField("", text: $code, prompt: Text("ABCD-EFGH-\u{2026}").foregroundColor(Theme.textTertiary))
                .font(Theme.mono.weight(.semibold))
                .textContentType(.oneTimeCode)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .privacySensitive()
                .fieldBox(radius: Theme.radiusField)
                .accessibilityLabel("Pairing code")
                .accessibilityValue(Text(""))
                .accessibilityIdentifier("controller.code")
        }
    }

    private func field(_ title: String, text: Binding<String>, prompt: String, identifier: String, mono: Bool = false,
                       capitalization: TextInputAutocapitalization = .never) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(Theme.meta.weight(.semibold)).foregroundStyle(Theme.textSecondary).accessibilityHidden(true)
            TextField("", text: text, prompt: Text(prompt).foregroundColor(Theme.textTertiary))
                .font(mono ? Theme.mono.weight(.semibold) : Theme.body)
                .autocorrectionDisabled()
                .textInputAutocapitalization(capitalization)
                .fieldBox(radius: Theme.radiusField)
                .accessibilityLabel(title)
                .accessibilityIdentifier(identifier)
        }
    }

    // MARK: Task

    private var taskCard: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            HStack(spacing: Theme.gapSmall) {
                TextField("", text: $task, prompt: Text("Type a task for that phone").foregroundColor(Theme.textTertiary))
                    .font(Theme.field)
                    .foregroundStyle(Theme.textPrimary)
                    .focused($composerFocused)
                    .submitLabel(.go)
                    .onSubmit(send)
                    .padding(.leading, 14)
                    .frame(maxWidth: .infinity, minHeight: Theme.minTarget)
                    .contentShape([.interaction, .accessibility], Rectangle())
                    .onTapGesture { composerFocused = true }
                    .disabled(!state.canStartTask)
                    .accessibilityLabel("Task for the other phone")
                    .accessibilityIdentifier("controller.composer")
                Button(action: send) { RoundIconLabel(icon: .send) }
                    .buttonStyle(.plain)
                    .disabled(!state.canStartTask || task.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityLabel("Start task on the other phone")
                    .accessibilityIdentifier("controller.send")
            }
            .padding(6)
            .frame(minHeight: Theme.composerHeight)
            .modifier(Bezeled(fill: Theme.surface, radius: Theme.radiusComposer, stroke: Theme.fieldBezel))
            if state.permissions?.startTasks == false {
                Text("That phone does not allow this device to start tasks.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .accessibilityIdentifier("controller.noStart")
            }
            if state.hasTask {
                Button {
                    error = model.controllerStop()
                } label: {
                    Label {
                        Text("Stop")
                    } icon: {
                        Image.decorative(.stop, size: Theme.iconStandard)
                    }
                }
                .buttonStyle(SecondaryButtonStyle())
                .disabled(!state.canStop)
                .accessibilityIdentifier("controller.stop")
            }
        }
    }

    private func send() {
        let text = task
        guard !text.trimmingCharacters(in: .whitespaces).isEmpty, state.canStartTask else { return }
        composerFocused = false
        error = model.controllerStart(text)
        // It comes back when it did not reach that phone (`takeBackTask`).
        if error == nil { task = "" }
    }

    /// A task that phone refused or did not confirm goes back where it was typed, with the
    /// reason. It is sent again only by a tap: it may be running there already.
    private func takeBackTask() {
        let why = state.returnedTask?.why
        guard let text = model.controllerTakeReturnedTask() else { return }
        task = task.isEmpty ? text : "\(text) \(task)"
        error = why
    }

    // MARK: Skills and workflows

    private func catalogSection(_ catalog: RemoteControllerModel.Catalog) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Skills and workflows")
            if catalog.isEmpty {
                Text("That phone has no skills or workflows to run.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 4)
                    .accessibilityIdentifier("controller.catalog.empty")
            } else {
                LongList(count: catalog.skills.count + catalog.workflows.count) {
                    ForEach(catalog.skills, id: \.id) { skill in
                        if skill.id != catalog.skills.first?.id { Divider().overlay(Theme.bezel) }
                        CatalogRow(entry: skill, icon: .skills, identifier: "controller.skill.\(skill.id)") {
                            error = model.controllerRunSkill(skill.id)
                        }
                    }
                    ForEach(catalog.workflows, id: \.id) { workflow in
                        if !catalog.skills.isEmpty || workflow.id != catalog.workflows.first?.id { Divider().overlay(Theme.bezel) }
                        CatalogRow(entry: workflow, icon: .workflows, identifier: "controller.workflow.\(workflow.id)") {
                            error = model.controllerRunWorkflow(workflow.id)
                        }
                    }
                }
                .card()
                // It comes back when a task ends, where a finger may be on its way to Stop.
                .strayTapGuard()
            }
        }
    }

    // MARK: Where the phone is

    /// The phone was not found where it was, nor by its announcement: the owner reads its
    /// address there and types it here. The pairing stays.
    private var addressCard: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Text("Is it at another address?").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
            Text("On that phone, open Control, then Remote control. It shows its address and port. You do not have to pair again.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
            addressFields
            Button("Connect") { error = model.controllerReconnect(host: host, port: port) }
                .buttonStyle(SecondaryButtonStyle())
                .disabled(host.isEmpty || port.isEmpty)
                .accessibilityIdentifier("controller.newAddress")
        }
        .padding(Theme.gutter)
        .card()
    }

    @ViewBuilder private var addressFields: some View {
        field("Address", text: $host, prompt: "192.168.1.20", identifier: "controller.host")
            .keyboardType(.numbersAndPunctuation)
        field("Port", text: $port, prompt: "51234", identifier: "controller.port")
            .keyboardType(.numberPad)
    }

    // MARK: Live view

    @ViewBuilder private var liveSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Screen layout")
            switch state.live {
            case .watching, .starting:
                LiveScreenView(viewer: model.controller.live.model, timeline: model.controllerTimeline,
                               frames: model.controllerFrames, identifierPrefix: "controller.live")
                Button("Stop watching") { error = model.controllerWatch(false) }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("controller.stopWatch")
            default:
                VStack(alignment: .leading, spacing: Theme.gap) {
                    Text(liveNote)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("controller.live.note")
                    Button("Watch the screen layout") { error = model.controllerWatch(true) }
                        .buttonStyle(SecondaryButtonStyle())
                        .disabled(!state.canWatch)
                        .accessibilityIdentifier("controller.watch")
                }
                .padding(Theme.gutter)
                .card()
            }
            Text(state.permissions?.seeScreenText == true
                ? "You see that phone\u{2019}s screen as a drawing, with the words on it (shortened), where Jarvis taps and what it types. Never pictures, and never the lock screen."
                : "You see that phone\u{2019}s screen as a drawing without its words, and where Jarvis taps. Its owner can show this device the words too (\u{201C}See what Jarvis sees\u{201D}). Never pictures, and never the lock screen.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 4)
        }
    }

    private var liveNote: String {
        switch state.live {
        case .denied:
            "That phone does not share its screen layout with this device. Its owner can turn on \u{201C}Watch the screen layout\u{201D} for it in Remote control."
        case .ended(let reason):
            reason.text + "."
        case .incompatible:
            "That phone runs a newer Jarvis. Update Jarvis on this device to see its screen layout."
        default:
            "Ask that phone for its screen layout. It shows it only if its owner allowed this device."
        }
    }

    // MARK: Timeline and connection

    private var entriesSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "What happened")
            let rows = Array(state.entries.suffix(30).reversed())
            VStack(spacing: 0) {
                if rows.isEmpty {
                    Text("Nothing yet.")
                        .font(Theme.body)
                        .foregroundStyle(Theme.textSecondary)
                        .padding(Theme.gutter)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                ForEach(Array(rows.enumerated()), id: \.element.id) { index, entry in
                    if index > 0 { Divider().overlay(Theme.bezel) }
                    HStack(alignment: .firstTextBaseline, spacing: Theme.gap) {
                        Image.decorative(entry.kind == .refusal ? .warningOutline : .hollowDot, size: Theme.iconCompact)
                            .foregroundStyle(entry.kind == .refusal ? Theme.warning : Theme.textTertiary)
                        Text(entry.text)
                            .font(Theme.body)
                            .foregroundStyle(Theme.textPrimary)
                            .fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 0)
                    }
                    .padding(Theme.gap)
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("controller.entry.\(index)")
                }
            }
            .card()
        }
    }

    @ViewBuilder private var connectionButtons: some View {
        AdaptiveStack {
            switch state.phase {
            case .connected, .connecting:
                Button("Disconnect") { model.controllerDisconnect() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("controller.disconnect")
            case .disconnected(let d) where !d.retrying:
                Button("Reconnect") { model.controllerReconnect() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("controller.reconnect")
            default:
                EmptyView()
            }
            Button("Forget") { confirmingForget = true }
                .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                .accessibilityIdentifier("controller.forget")
        }
    }
}

/// One skill or workflow of the other phone, with the button that runs it there.
private struct CatalogRow: View {
    var entry: CatalogEntry
    var icon: JarvisIcon
    var identifier: String
    var run: () -> Void

    var body: some View {
        HStack(spacing: Theme.gap) {
            Image.decorative(icon, size: Theme.iconStandard).foregroundStyle(Theme.textSoft)
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.name).font(Theme.body).foregroundStyle(Theme.textPrimary)
                if !entry.summary.isEmpty {
                    Text(entry.summary).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            Button(action: run) { RoundIconLabel(icon: .play, filled: false) }
                .buttonStyle(.plain)
                .accessibilityLabel("Run \(entry.name) on the other phone")
                .accessibilityIdentifier(identifier)
        }
        .padding(.leading, Theme.gutter)
        .padding(.trailing, Theme.gap)
        .padding(.vertical, 8)
    }
}

/// What a skill of the other phone asks for. It closes by itself once that phone has begun, so
/// that what was typed is still here when the skill does not start.
private struct RemoteSkillForm: View {
    @EnvironmentObject private var model: AppModel
    /// As it was when it opened: what the sheet shows while it closes.
    var opened: RemoteControllerModel.SkillForm
    @State private var values: [String: String] = [:]

    private var form: RemoteControllerModel.SkillForm { model.controllerState.form ?? opened }
    private var isStarting: Bool { model.controllerState.isSendingTask }

    var body: some View {
        SheetPage {
            Chip(text: form.skill.name, icon: .skills, foreground: Theme.textSoft, fill: Theme.raisedHigh)
            Text(form.skill.params.count == 1 ? "That phone needs one more detail" : "That phone needs a few more details")
                .font(Theme.question)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("controller.form.title")
            VStack(alignment: .leading, spacing: Theme.gap) {
                SkillValueFields(params: form.skill.params, values: $values, identifier: "controller.form")
                if let problem = form.problem {
                    InlineError(text: problem, identifier: "controller.form.error")
                }
            }
        } buttons: {
            AdaptiveStack {
                Button(isStarting ? "Close" : "Cancel") { model.controllerCloseForm() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("controller.form.cancel")
                Button(isStarting ? "Starting\u{2026}" : "Run") { model.controllerRunForm(values) }
                    .buttonStyle(PrimaryButtonStyle())
                    .disabled(isStarting)
                    .accessibilityIdentifier("controller.form.run")
            }
        }
    }
}

/// The step line the phone sent: detail only where it shares it.
private struct ProgressLines: View {
    var progress: RemoteControllerModel.Progress

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if progress.waitingForUnlock {
                Text("Waiting for the phone to be unlocked").font(Theme.body).foregroundStyle(Theme.warning)
            } else if progress.coarse {
                Text("Working").font(Theme.body).foregroundStyle(Theme.textSoft)
            } else {
                Text(["Step \(progress.step)", RemoteControllerModel.phaseTitle(progress.phase), progress.app]
                    .compactMap { $0 }.joined(separator: " \u{00B7} "))
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSoft)
                if let text = progress.screenText, !text.isEmpty {
                    Text(text)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textTertiary)
                        .lineLimit(3)
                }
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("controller.progress")
    }
}

/// The phone's question as text rows only (never a picture). Answer buttons only where that
/// phone said this device may answer; otherwise "Answer on the phone".
private struct QuestionCard: View {
    @EnvironmentObject private var model: AppModel
    var question: RemoteControllerModel.Question
    @Binding var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Chip(text: riskCategoryTitle(question.category), icon: .askOwner, foreground: Theme.warning, fill: Theme.warningFill)
                .accessibilityIdentifier("controller.question.category")
            Text(question.summary)
                .font(Theme.rowTitle)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("controller.question.summary")
            if question.canApprove {
                AdaptiveStack {
                    Button("Decline") { error = model.controllerAnswer(approved: false, to: question.requestId) }
                        .buttonStyle(SecondaryButtonStyle())
                        .accessibilityIdentifier("controller.decline")
                    Button("Approve") { error = model.controllerAnswer(approved: true, to: question.requestId) }
                        .buttonStyle(PrimaryButtonStyle())
                        .accessibilityIdentifier("controller.approve")
                }
                .disabled(question.isAnswered)
                // The next question can take the place of the last within a moment: a second tap
                // meant for that one never answers this one.
                .strayTapGuard()
            } else {
                Label {
                    Text("Answer on the phone")
                } icon: {
                    Image.decorative(.lock, size: Theme.iconCompact)
                }
                .font(Theme.meta.weight(.semibold))
                .foregroundStyle(Theme.textSoft)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("controller.answerOnPhone")
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.raised)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("controller.question")
    }
}
