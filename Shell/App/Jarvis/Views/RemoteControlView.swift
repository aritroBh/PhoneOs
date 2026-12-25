import SwiftUI
import UIKit
import CoreImage
import CoreImage.CIFilterBuiltins
import JarvisCore
import JarvisKit

/// Remote control (PLAN §2.7): the master switch, paired devices with what each may do,
/// pairing (code and QR, expiring), the audit log. Pushed from Control.
struct RemoteControlView: View {
    @EnvironmentObject private var model: AppModel
    @State private var pairing = false
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "Remote control", subtitle: "Start and watch tasks from your other devices. This iPhone stays in charge.",
                            identifier: "remote.title")

                VStack(alignment: .leading, spacing: 0) {
                    Toggle(isOn: Binding(
                        get: { model.settings.remoteControlEnabled },
                        set: { model.setRemoteEnabled($0) }
                    )) {
                        Text("Remote control").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    }
                    .tint(Theme.connected)
                    .padding(.horizontal, Theme.gutter)
                    .frame(minHeight: 56)
                    .accessibilityIdentifier("remote.enabled")
                    Divider().overlay(Theme.bezel)
                    Text("Devices you pair here can start, watch and stop tasks over the same Wi-Fi while Jarvis is open on this phone. Every task still follows your rules, and approvals stay on this phone unless you allow them for a device.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(Theme.gutter)
                    if model.settings.remoteControlEnabled {
                        statusLine
                    }
                }
                .card()

                if model.remoteDevicesRefused { refusedSection }
                if model.remoteUnsaved {
                    InlineError(text: RemoteControlService.unsavedMessage, identifier: "remote.unsaved")
                }
                if let message = error ?? model.remoteError, message != RemoteControlService.unsavedMessage || !model.remoteUnsaved {
                    InlineError(text: message, identifier: "remote.error")
                }

                if model.settings.remoteControlEnabled && model.remoteStatus != .off {
                    if model.remoteStatus == .networkRefused {
                        Button("Open Settings") { model.openPhoneSettings() }
                            .buttonStyle(SecondaryButtonStyle())
                            .accessibilityIdentifier("remote.openSettings")
                    }
                    if !model.remoteAddresses.isEmpty { connectionDetails }
                    pairSection
                    if !model.remotePending.isEmpty { pendingSection }
                    devicesSection
                }

                NavigationLink {
                    ControllerView()
                } label: {
                    NavRow(icon: .remote, title: "Control another phone", detail: model.controllerState.phoneLine)
                        .card()
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("remote.controlAnother")

                NavigationLink {
                    RemoteAuditView()
                } label: {
                    NavRow(icon: .log, title: "What devices did",
                           detail: model.remoteAudit.isEmpty ? "Nothing yet" : "\(model.remoteAudit.count) \(model.remoteAudit.count == 1 ? "entry" : "entries")")
                        .card()
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("remote.audit")
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            model.remoteControlSeen()
            // The row of the other phone says how it stands with it, also after a start of Jarvis.
            model.controllerActivate()
        }
        .sheet(isPresented: $pairing, onDismiss: { model.cancelPairing() }) {
            PairingSheet()
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
    }

    /// The saved list of devices cannot be used (damaged, or from a newer Jarvis). Only the owner
    /// goes on without it.
    private var refusedSection: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            Text("No device can connect, because the list of your paired devices cannot be used. You can start again without it and pair your devices once more. The old list is kept.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
            Button("Start again without devices") { error = model.startRemoteAgainWithoutDevices() }
                .buttonStyle(PrimaryButtonStyle())
                .accessibilityIdentifier("remote.startAgain")
        }
    }

    /// Where another device reaches this phone: the address and port to type there, beside
    /// the pairing code (shown in the pairing sheet).
    private var connectionDetails: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "This phone's address")
            VStack(alignment: .leading, spacing: Theme.gapSmall) {
                ForEach(Array(model.remoteAddresses.enumerated()), id: \.offset) { index, address in
                    Text(Self.text(address))
                        .font(Theme.mono.weight(.semibold))
                        .foregroundStyle(Theme.textPrimary)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("remote.address.\(index)")
                }
                Text("Only if the other device does not list this phone under Control another phone: type this address and port there.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        }
    }

    fileprivate static func text(_ address: RemotePhoneAddress) -> String {
        switch address {
        case .host(let host, let port): "Address \(host) \u{00B7} port \(port)"
        default: address.description
        }
    }

    private var statusLine: some View {
        let (text, color): (String, Color) = switch model.remoteStatus {
        case .off: ("Off", Theme.textTertiary)
        case .starting: ("Getting ready…", Theme.warning)
        // Not "listening": that is what the microphone does.
        case .listening(let detail): ("Ready for your devices" + (detail.map { " · \($0)" } ?? ""), Theme.connected)
        case .failed(let why): ("Devices cannot connect: \(why)", Theme.error)
        case .networkRefused: (LocalNetwork.refusedText, Theme.error)
        case .storeProblem(let why): (why, Theme.error)
        }
        return HStack(spacing: Theme.gapSmall) {
            StatusDot(color: color)
            Text(text).font(Theme.meta).foregroundStyle(Theme.textSoft).fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.bottom, Theme.gap)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("remote.status")
    }

    @ViewBuilder private var pairSection: some View {
        let lockedFor = model.pairingLockedForSeconds
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            Button {
                error = model.openPairing()
                if error == nil { pairing = true }
            } label: {
                Label {
                    Text("Pair a device")
                } icon: {
                    Image.decorative(.qrCode, size: Theme.iconStandard)
                }
            }
            .buttonStyle(PrimaryButtonStyle())
            .disabled(lockedFor > 0)
            .accessibilityIdentifier("remote.pair")
            if lockedFor > 0 {
                Text("Too many wrong codes were tried. You can pair again in \(OwnerText.duration(ms: lockedFor * 1_000)).")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.warning)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("remote.lockout")
            }
        }
    }

    /// Devices paired with a code that wait for the owner's Confirm (they hold nothing).
    private var pendingSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Waiting for your confirmation")
            ForEach(Array(model.remotePending.enumerated()), id: \.element.device.id) { index, pending in
                PendingDeviceRow(pending: pending, prefix: "remote.pending.\(index)", error: $error)
                    .card()
            }
        }
    }

    @ViewBuilder private var devicesSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Devices")
            if model.remoteDevices.isEmpty {
                Text("No devices paired yet.")
                    .font(Theme.body)
                    .foregroundStyle(Theme.textSecondary)
                    .padding(Theme.gutter)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .card()
                    .accessibilityIdentifier("remote.noDevices")
            }
            ForEach(Array(model.remoteDevices.enumerated()), id: \.element.id) { index, device in
                DeviceCard(device: device, index: index, error: $error)
            }
        }
    }
}

/// A device paired with the code and waiting for the owner: its name and check string,
/// Confirm and Remove. Anyone who saw the code can pair; only the owner, comparing the
/// numbers with the device they paired, lets it in.
private struct PendingDeviceRow: View {
    @EnvironmentObject private var model: AppModel
    var pending: PendingDevice
    var prefix: String
    @Binding var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Text(pending.device.name)
                .font(Theme.rowTitle)
                .foregroundStyle(Theme.textPrimary)
                .accessibilityIdentifier("\(prefix).name")
            Text(pending.check)
                .font(Theme.checkNumbers)
                .foregroundStyle(Theme.textPrimary)
                // One line whatever the text size: the numbers are compared as a whole.
                .lineLimit(1)
                .minimumScaleFactor(0.5)
                .accessibilityLabel(pending.check)
                .accessibilityIdentifier("\(prefix).check")
            Text("Confirm only if the other device shows the same numbers. If it shows other numbers or none, or if you did not pair it, tap Remove. Until you confirm it, it can do nothing, and after 10 minutes it is removed.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
            AdaptiveStack {
                Button("Remove") { error = model.removeDevice(pending.device.id) }
                    .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                    .accessibilityIdentifier("\(prefix).remove")
                Button("Confirm") { model.confirmDevice(pending.device.id) { error = $0 } }
                    .buttonStyle(PrimaryButtonStyle())
                    .accessibilityIdentifier("\(prefix).confirm")
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(prefix)
    }
}

/// One paired device: name, connection, what it may do, rename, remove.
private struct DeviceCard: View {
    @EnvironmentObject private var model: AppModel
    var device: DeviceInfo
    var index: Int
    @Binding var error: String?
    @State private var renaming = false
    @State private var newName = ""
    @State private var confirmingRemove = false

    private var connected: Bool { model.remoteConnected.contains(device.id) }
    private var prefix: String { "remote.device.\(index)" }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Theme.gap) {
                Image.decorative(.model, size: Theme.iconStandard)
                    .foregroundStyle(Theme.textSoft)
                    .frame(width: Theme.rowTile, height: Theme.rowTile)
                    .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement))
                VStack(alignment: .leading, spacing: 2) {
                    Text(device.name).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                        .accessibilityIdentifier("\(prefix).name")
                    HStack(spacing: 6) {
                        StatusDot(color: connected ? Theme.connected : Theme.textTertiary)
                        Text(connected ? "Connected now" : "Not connected").font(Theme.meta).foregroundStyle(Theme.textSecondary)
                    }
                }
                Spacer()
            }
            .padding(Theme.gutter)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier(prefix)
            Divider().overlay(Theme.bezel)
            permissionRow("Start and stop tasks", isOn: device.permissions.startTasks, id: "startTasks") { p, on in
                p.startTasks = on
                p.seeProgress = on
            }
            note("It can give Jarvis a task and run your skills and workflows, so it sees their names and what they are for. One with a password or a code in its name is not shown there.")
                .padding(.bottom, Theme.gap)
                .accessibilityIdentifier("\(prefix).startTasksNote")
            Divider().overlay(Theme.bezel)
            permissionRow("See what Jarvis sees", isOn: device.permissions.seeScreenText, id: "seeScreen") { p, on in
                p.seeScreenText = on
            }
            note("Sends this device the text on the screen, what Jarvis asks you, and the result. With this and Watch the screen layout off, it learns only the names of your skills and workflows, and that a task runs, waits for you or is over.")
                .padding(.bottom, Theme.gap)
                .accessibilityIdentifier("\(prefix).seeScreenNote")
            Divider().overlay(Theme.bezel)
            permissionRow("Approve for you", isOn: device.permissions.approve, id: "approve") { p, on in
                p.approve = on
            }
            NeverRemoteNote(identifier: "\(prefix).neverRemote")
                .padding(.horizontal, Theme.gutter)
                .padding(.bottom, Theme.gap)
            Divider().overlay(Theme.bezel)
            watchScreenRow
            Divider().overlay(Theme.bezel)
            AdaptiveStack {
                Button("Rename") {
                    newName = device.name
                    renaming = true
                }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("\(prefix).rename")
                Button("Remove") { confirmingRemove = true }
                    .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                    .accessibilityIdentifier("\(prefix).remove")
            }
            .padding(Theme.gap)
        }
        .card()
        .alert("Rename device", isPresented: $renaming) {
            TextField("Name", text: $newName)
                .accessibilityIdentifier("\(prefix).newName")
            Button("Cancel", role: .cancel) {}
            Button("Save") { error = model.renameDevice(device.id, to: newName) }
        }
        .alert("Remove \(device.name)?", isPresented: $confirmingRemove) {
            Button("Remove", role: .destructive) { error = model.removeDevice(device.id) }
                .accessibilityIdentifier("\(prefix).confirmRemove")
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It is disconnected at once, and a task it started stops. To use it again you have to pair it again.")
        }
    }

    private var watching: Bool { model.remoteWatching.contains(device.id) }

    /// "Watch the screen layout": kept beside the permissions above (stored with the
    /// device, off by default); it never changes what may be approved.
    private var watchScreenRow: some View {
        VStack(alignment: .leading, spacing: 0) {
            Toggle(isOn: Binding(
                get: { device.watchScreen },
                set: { on in model.setWatchScreen(device.id, on) { error = $0 } }
            )) {
                Text("Watch the screen layout").font(Theme.body).foregroundStyle(Theme.textPrimary)
            }
            .tint(Theme.connected)
            .padding(.horizontal, Theme.gutter)
            .frame(minHeight: 52)
            .accessibilityIdentifier("\(prefix).watchScreen")
            note("Shows this device your screen as a drawing without its words, and where Jarvis taps. With \u{201C}See what Jarvis sees\u{201D} also the words on it (shortened) and what it types. Never pictures, and never the lock screen.")
                .padding(.bottom, Theme.gap)
                .accessibilityIdentifier("\(prefix).watchScreenNote")
            if watching {
                HStack(spacing: 6) {
                    StatusDot(color: Theme.connected)
                    Text("Watching now").font(Theme.meta).foregroundStyle(Theme.textSecondary)
                }
                .padding(.horizontal, Theme.gutter)
                .padding(.bottom, Theme.gap)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("\(prefix).watchingNow")
            }
        }
    }

    /// What a switch gives to the device, under it.
    private func note(_ text: String) -> some View {
        Text(text)
            .font(Theme.meta)
            .foregroundStyle(Theme.textTertiary)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, Theme.gutter)
    }

    private func permissionRow(_ title: String, isOn: Bool, id: String,
                               change: @escaping (inout RemotePermissions, Bool) -> Void) -> some View {
        Toggle(isOn: Binding(
            get: { isOn },
            set: { on in
                var p = device.permissions
                change(&p, on)
                model.setPermissions(device.id, p) { error = $0 }
            }
        )) {
            Text(title).font(Theme.body).foregroundStyle(Theme.textPrimary)
        }
        .tint(Theme.connected)
        .padding(.horizontal, Theme.gutter)
        .frame(minHeight: 52)
        .accessibilityIdentifier("\(prefix).\(id)")
    }
}

/// The fixed list of what no device can ever approve, from the core.
struct NeverRemoteNote: View {
    @EnvironmentObject private var model: AppModel
    var identifier: String

    private var names: String {
        let titles = model.neverRemoteCategories.map { category -> String in
            RiskCategoryOption(category)?.title.lowercased() ?? riskCategoryTitle(category).lowercased()
        }
        return titles.joined(separator: ", ")
    }

    var body: some View {
        Text("Always approved on this phone, also when this is on: \(names).")
            .font(Theme.meta)
            .foregroundStyle(Theme.textTertiary)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityIdentifier(identifier)
    }
}

/// The pairing code and its QR, with the time left. The code is read from the model each
/// second and is gone once the offer is used, cancelled or expired; nothing keeps a copy.
private struct PairingSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var error: String?
    /// The devices that were paired when the sheet opened, and whether one has waited for the
    /// owner's Confirm since: they tell how the code came to its end.
    @State private var before: Set<String> = []
    @State private var waited = false

    var body: some View {
        SheetPage(detents: [.large]) {
            Chip(text: "Pair a device", icon: .qrCode, foreground: Theme.textSoft, fill: Theme.raisedHigh)
            TimelineView(.periodic(from: .now, by: 1)) { _ in
                let seconds = model.pairingSecondsLeft()
                if let offer = model.remotePairing, seconds > 0 {
                    offerView(offer, seconds: seconds)
                } else if !model.remotePending.isEmpty {
                    VStack(alignment: .leading, spacing: Theme.gap) {
                        ended("Paired. Confirm it only if the other device shows the same numbers.")
                        ForEach(Array(model.remotePending.enumerated()), id: \.element.device.id) { index, pending in
                            PendingDeviceRow(pending: pending, prefix: "remote.pair.pending.\(index)", error: $error)
                                .card(fill: Theme.raised)
                        }
                    }
                } else {
                    ended(RemotePairingEnd(before: before, now: model.remoteDevices, waited: waited).text)
                }
            }
            if let error {
                InlineError(text: error, identifier: "remote.pair.error")
            }
        } buttons: {
            Button(model.remotePairing == nil ? "Close" : "Cancel") {
                model.cancelPairing()
                dismiss()
            }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("remote.pair.cancel")
        }
        .onAppear { before = Set(model.remoteDevices.map(\.id)) }
        // The phone would go dark after its Auto-Lock time, often half a minute, and what the other
        // device connects to with it. Awake for as long as the code is good and this page is open.
        .task(id: model.remotePairing?.expiresAtMs) {
            guard model.remotePairing != nil else { return }
            UIApplication.shared.isIdleTimerDisabled = true
            defer { UIApplication.shared.isIdleTimerDisabled = false }
            try? await Task.sleep(for: .seconds(model.pairingSecondsLeft()))
        }
        .onChange(of: model.remotePending.isEmpty, initial: true) { _, none in
            if !none { waited = true }
        }
    }

    private func ended(_ text: String) -> some View {
        Text(text)
            .font(Theme.question)
            .foregroundStyle(Theme.textPrimary)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
            .accessibilityIdentifier("remote.pair.ended")
    }

    @ViewBuilder private func offerView(_ offer: RemotePairingOffer, seconds: Int) -> some View {
        VStack(alignment: .leading, spacing: Theme.gutter) {
            Text("On the other device, open Jarvis, not the Camera app: Control, Remote control, Control another phone. Tap this phone there and scan this, or type the code. It works once.")
                .font(Theme.body)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
            if let qr = QRCode.image(offer.qrPayload.reveal()) {
                Image(decorative: qr, scale: 1)
                    .interpolation(.none)
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: 240, maxHeight: 240)
                    .padding(12)
                    .background(RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous).fill(Color.white))
                    .frame(maxWidth: .infinity)
                    .accessibilityElement()
                    .accessibilityLabel("Pairing QR code")
                    .accessibilityIdentifier("remote.pair.qr")
            }
            Text(offer.code.reveal())
                .font(Theme.pairingCode)
                .foregroundStyle(Theme.textPrimary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity)
                .textSelection(.disabled)
                .accessibilityLabel("Pairing code")
                .accessibilityIdentifier("remote.pair.code")
            // Not every network lets the phones find each other, and closing this page to look the
            // address up withdraws the code.
            if let address = model.remoteAddresses.first {
                Text("Not listed there? Type this too: \(RemoteControlView.text(address))")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity)
                    .accessibilityIdentifier("remote.pair.address")
            }
            Text("Expires in \(seconds / 60):" + String(format: "%02d", seconds % 60))
                .font(Theme.meta.monospacedDigit())
                .foregroundStyle(Theme.textTertiary)
                .frame(maxWidth: .infinity)
                .accessibilityIdentifier("remote.pair.countdown")
            if model.remoteWrongCodes > 0 {
                let locked = model.pairingLockedForSeconds
                Text("\(model.remoteWrongCodes) wrong \(model.remoteWrongCodes == 1 ? "code was" : "codes were") tried."
                     + (locked > 0 ? " This code works again in \(OwnerText.duration(ms: locked * 1_000))." : "")
                     + " If that was not you, someone on this Wi-Fi is guessing. The code is too long to guess, and no device gets in without your Confirm here.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.warning)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("remote.pair.wrongCodes")
            }
        }
    }
}

/// QR images with CoreImage's `CIQRCodeGenerator`.
enum QRCode {
    static func image(_ payload: String, scale: CGFloat = 10) -> CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(payload.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: scale, y: scale)) else { return nil }
        return CIContext().createCGImage(output, from: output.extent)
    }
}

/// Everything remote control did and refused, newest first.
struct RemoteAuditView: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.gap) {
                ScreenTitle(title: "What devices did",
                            subtitle: "Which devices were paired or connected, what they asked for, and what this phone refused.",
                            identifier: "remote.audit.title")
                if model.remoteAudit.isEmpty {
                    Text("Nothing yet.").font(Theme.body).foregroundStyle(Theme.textSecondary)
                        .accessibilityIdentifier("remote.audit.empty")
                } else {
                    LongList(count: model.remoteAudit.count) {
                        ForEach(Array(model.remoteAudit.enumerated()), id: \.element.id) { index, record in
                            if index > 0 { Divider().overlay(Theme.bezel) }
                            row(record).accessibilityIdentifier("remote.audit.row.\(index)")
                        }
                    }
                    .card()
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
    }

    private func row(_ record: RemoteAuditRecord) -> some View {
        let when = [record.device, record.at.formatted(date: .abbreviated, time: .standard)].compactMap { $0 }.joined(separator: " · ")
        return HStack(alignment: .firstTextBaseline, spacing: Theme.gap) {
            Image.decorative(record.isWarning ? .warningOutline : .hollowDot, size: Theme.iconCompact)
                .foregroundStyle(record.isWarning ? Theme.warning : Theme.textTertiary)
            VStack(alignment: .leading, spacing: 2) {
                Text(record.text).font(Theme.body).foregroundStyle(Theme.textPrimary)
                Text(when).font(Theme.meta).foregroundStyle(Theme.textSecondary)
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(Theme.gap)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel((record.isWarning ? "Warning. " : "") + "\(record.text). \(when)")
    }
}
