import SwiftUI
import UIKit
import JarvisCore
import JarvisKit

/// The confirmation gate (`HumanGate.confirm`): category chip, a picture of the screen from
/// when Jarvis asked with the target outlined (`ApprovalPreview`; the screenshot when "Show
/// the real screen when Jarvis asks" is on and a checked frame of that very observation was
/// kept, else its layout), question, the app and the control, warnings, Decline / Approve. The
/// picture gives way first when there is little room, so Decline and Approve stay where they are.
struct ConfirmationSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    var prompt: HumanPrompt
    var request: ConfirmRequest
    @State private var images = ApprovalImageCache()
    @State private var enlarged = false
    /// How high the sheet stands; `nil` until it has appeared (`height`).
    @State private var detent: PresentationDetent?
    @AccessibilityFocusState private var questionFocused: Bool

    /// The picture of this very question, while it is the one pending.
    private var preview: ApprovalPreview? {
        guard let preview = model.approvalPreview(for: prompt), preview.isLive(pending: model.prompt) else { return nil }
        return preview
    }

    /// The screenshot, never while the app is not active (app switcher snapshot).
    private func image(for preview: ApprovalPreview) -> UIImage? {
        guard scenePhase == .active else { return nil }
        return images.image(for: preview, in: model.approvalFrames)
    }

    private func open() {
        var transaction = Transaction()
        transaction.disablesAnimations = reduceMotion
        withTransaction(transaction) { enlarged = true }
    }

    /// The control the model chose, as the owner would call it ("Button “Delete account”"),
    /// when the request came from a model step.
    private var elementLine: String? {
        guard let index = model.live.chosen,
              let element = model.live.sight.first(where: { $0.index == index }) else { return nil }
        let name = element.label.isEmpty ? element.placeholder ?? "" : element.label
        return name.isEmpty ? element.role : "\(element.role) “\(name)”"
    }

    private var appName: String {
        model.settings.appTrust.first { $0.bundleIdPrefix == request.app }?.name ?? model.name(ofApp: request.app)
    }

    /// The app's name with its id: a name alone can be imitated.
    private var appLine: String { appName == request.app ? appName : "\(appName) (\(request.app))" }

    private var wording: ConfirmationWording { ConfirmationWording(request, appName: appName) }

    /// All of the screen when there is a picture: in half of it nothing on the picture could be
    /// made out. Else half, until the question turns out not to fit (`body`).
    private var height: PresentationDetent { detent ?? (preview == nil ? .medium : .large) }

    var body: some View {
        VStack(spacing: Theme.gap) {
            // Everything at a glance when it fits, with the picture taking what is left. Else
            // the sheet opens to its full height and the question scrolls: it is never cut off,
            // and the buttons never leave the screen.
            ViewThatFits(in: .vertical) {
                VStack(alignment: .leading, spacing: Theme.gutter) {
                    question(pictureHeight: nil)
                    Spacer(minLength: 0).layoutPriority(-2)
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: Theme.gutter) { question(pictureHeight: Theme.approvalPreviewScrollingHeight) }
                        .padding(.bottom, 4)
                }
                .onAppear { detent = .large }
            }
            AdaptiveStack {
                Button("Decline") { model.decline(prompt) }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("confirm.decline")
                    .accessibilitySortPriority(Reading.decline)
                // The sheet comes up over Stop, and Approve is where a finger on its way there lands.
                Button("Approve") { model.approve(prompt) }
                    .buttonStyle(PrimaryButtonStyle())
                    .accessibilityIdentifier("confirm.approve")
                    .strayTapGuard()
                    .id(prompt.id)
                    .accessibilitySortPriority(Reading.approve)
            }
            if model.launch.playground && model.launch.voiceScripted {
                // The voice UI test's evidence: scripted words reached the core while this
                // question was open (and approved nothing).
                Text("Heard while asking: \(model.voiceHeardDuringQuestion)")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .accessibilityIdentifier("voice.qa.heard")
                    .accessibilitySortPriority(Reading.last)
            }
            BackgroundQALine(place: "sheet")
        }
        .padding(.horizontal, 20)
        .padding(.top, 28)
        .padding(.bottom, 12)
        .accessibilityElement(children: .contain)
        .presentationDetents([.medium, .large], selection: Binding(get: { height }, set: { detent = $0 }))
        .presentationDragIndicator(.visible)
        .presentationBackground(Theme.sheet)
        .presentationCornerRadius(Theme.radiusSheet)
        .onAppear {
            // Kept from here on: the picture goes with the answer, the sheet must not shrink then.
            detent = height
            // VoiceOver starts at the question, never on a button.
            questionFocused = true
        }
        // The decoded screenshot goes with the question.
        .onChange(of: preview == nil) { _, gone in
            if gone { images.reset() }
        }
        .onDisappear { images.reset() }
    }

    /// The order VoiceOver reads the sheet in, whatever the layout: what will happen, where,
    /// the warning, then the buttons, Approve after Decline. Higher is read earlier; 0 is what
    /// everything else has, also a scrolling question as a whole, so no button comes before it.
    private enum Reading {
        static let title = 9.0, subtitle = 8.0, question = 7.0, place = 6.0, picture = 5.0, caption = 4.0
        static let warning = 3.0, warningLines = 2.0, decline = 0.0, approve = -1.0, last = -2.0
    }

    /// `pictureHeight`: fixed inside a scrolling page, `nil` when the picture takes what is left.
    @ViewBuilder
    private func question(pictureHeight: CGFloat?) -> some View {
        Chip(text: wording.chip, icon: .warning,
             foreground: Theme.warning, fill: Theme.warningFill)
            .accessibilityIdentifier("confirm.category")
            .accessibilitySortPriority(Reading.warning)
        if let preview {
            VStack(spacing: 6) {
                ApprovalPreviewThumbnail(preview: preview, screen: model.approvalScreen(preview),
                                         image: image(for: preview), onOpen: { open() })
                    // The ideal height is the least it needs: `ViewThatFits` asks for it.
                    .frame(maxWidth: .infinity, minHeight: pictureHeight ?? Theme.approvalPreviewMinHeight,
                           idealHeight: pictureHeight ?? Theme.approvalPreviewMinHeight,
                           maxHeight: pictureHeight ?? Theme.approvalPreviewMaxHeight)
                    .accessibilitySortPriority(Reading.picture)
                Text(preview.caption)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .center)
                    .accessibilityIdentifier("confirm.preview.caption")
                    .accessibilitySortPriority(Reading.caption)
            }
            .layoutPriority(-1)
            .fullScreenCover(isPresented: $enlarged) {
                ApprovalPreviewFullScreen(preview: preview, screen: model.approvalScreen(preview),
                                          image: image(for: preview), onClose: { enlarged = false })
                    .preferredColorScheme(.dark)
            }
        }
        Text(wording.title)
            .font(Theme.question)
            .foregroundStyle(Theme.textPrimary)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
            .accessibilityIdentifier("confirm.title")
            .accessibilityFocused($questionFocused)
            .accessibilitySortPriority(Reading.title)
        if let subtitle = wording.subtitle {
            Text(subtitle)
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("confirm.subtitle")
                .accessibilitySortPriority(Reading.subtitle)
        }
        let lines = ConfirmationQuestion(request)
        if !lines.facts.isEmpty {
            ConfirmationLines(lines: lines.facts, spoken: lines.spokenFacts, identifier: "confirm.summary")
                .accessibilitySortPriority(Reading.question)
        }
        VStack(alignment: .leading, spacing: 4) {
            Text(appLine)
                .font(Theme.monoSmall)
                .foregroundStyle(Theme.textTertiary)
                .accessibilityLabel("In \(appLine)")
                .accessibilityIdentifier("confirm.app")
            if let elementLine {
                Text(elementLine)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textPrimary)
                    .accessibilityIdentifier("confirm.element")
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.well, radius: Theme.radiusElement)
        .accessibilityElement(children: .contain)
        .accessibilitySortPriority(Reading.place)
        if !lines.warnings.isEmpty {
            ConfirmationLines(lines: lines.warnings, spoken: lines.spokenWarnings, identifier: "confirm.warnings")
                .accessibilitySortPriority(Reading.warningLines)
        }
    }
}

/// Lines of the core's question, part by part (`ConfirmationQuestion`, from the request's
/// rows): the action prominent; what is sent, the recipient fields and the amounts as labelled
/// rows; what the page itself says set apart in a secondary colour, labelled as from the page;
/// or its warnings, in the warning colour. A request without rows shows its summary. For
/// VoiceOver the lines are one element reading each with its label.
private struct ConfirmationLines: View {
    var lines: [ConfirmationQuestion.Line]
    var spoken: String
    var identifier: String

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(lines) { line in
                QuestionLineView(line: line)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spoken)
        .accessibilityIdentifier(identifier)
    }
}

/// One line of the question.
private struct QuestionLineView: View {
    var line: ConfirmationQuestion.Line

    private var isPage: Bool { line.style == .page }

    private var font: Font {
        switch line.style {
        case .action: return Theme.rowTitle
        default: return Theme.body
        }
    }

    private var textColor: Color {
        switch line.style {
        case .action: return Theme.textPrimary
        case .fact: return Theme.textSoft
        case .page: return Theme.textSecondary
        case .warning: return Theme.warning
        case .plain: return Theme.textSoft
        }
    }

    private var labelColor: Color {
        line.style == .warning ? Theme.warning : Theme.textTertiary
    }

    var body: some View {
        // A warning is marked, not only yellow.
        HStack(alignment: .firstTextBaseline, spacing: Theme.gapSmall) {
            if line.style == .warning {
                Image.decorative(.warning, size: Theme.iconCompact).foregroundStyle(Theme.warning)
            }
            VStack(alignment: .leading, spacing: 2) {
                if let label = line.label {
                    Text(label)
                        .font(Theme.meta)
                        .foregroundStyle(labelColor)
                }
                Text(line.text)
                    .font(font)
                    .foregroundStyle(textColor)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.leading, isPage ? 10 : 0)
        .overlay(alignment: .leading) {
            if isPage {
                Rectangle()
                    .fill(Theme.textTertiary)
                    .frame(width: 2)
            }
        }
    }
}

/// `HumanGate.answer`: the question and a text field.
struct QuestionSheet: View {
    @EnvironmentObject private var model: AppModel
    var prompt: HumanPrompt
    var question: String
    @State private var answer = ""

    var body: some View {
        SheetPage {
            Chip(text: "Jarvis has a question", icon: .info, foreground: Theme.warning, fill: Theme.warningFill)
            Text(question)
                .font(Theme.question)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("question.text")
            TextField("", text: $answer, prompt: Text("Your answer").foregroundColor(Theme.textTertiary))
                .font(Theme.field)
                .fieldBox(radius: Theme.radiusField)
                .accessibilityLabel("Your answer")
                .accessibilityIdentifier("question.field")
        } buttons: {
            AdaptiveStack {
                Button("Stop task") { model.stop() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("question.stop")
                Button("Send") { model.reply(prompt, answer) }
                    .buttonStyle(PrimaryButtonStyle())
                    .disabled(answer.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("question.send")
            }
        }
    }
}

/// A workflow's "Ask you" step: the question, No / Yes.
struct YesNoSheet: View {
    @EnvironmentObject private var model: AppModel
    var prompt: HumanPrompt
    var question: String

    var body: some View {
        SheetPage {
            Chip(text: "Your workflow asks", icon: .workflows, foreground: Theme.warning, fill: Theme.warningFill)
            Text(question)
                .font(Theme.question)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("yesno.text")
        } buttons: {
            AdaptiveStack {
                Button("No") { model.answer(prompt, yes: false) }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("yesno.no")
                // It comes up over Stop workflow.
                Button("Yes") { model.answer(prompt, yes: true) }
                    .buttonStyle(PrimaryButtonStyle())
                    .accessibilityIdentifier("yesno.yes")
                    .strayTapGuard()
                    .id(prompt.id)
            }
        }
    }
}
