import SwiftUI
import UIKit
import JarvisCore
import JarvisKit

/// The Live view: a phone-shaped viewer of the screen Jarvis acts on, with a cursor that
/// glides to each target and shows the tap, long press or swipe, a caption, and replay
/// controls (step back, play, step forward, scrubber, speed, Live).
///
/// Everything it shows is decided in the core (`JarvisViewer`, through `LiveViewModel`):
/// once per frame of `TimelineView(.animation)` the scene says which screen and step to
/// show, the caption and tone, and where the cursor, target outline and swipe trail are in
/// view points. This view only draws. The `TimelineView` is paused whenever nothing moves
/// (the scene's `needsFrames`). The real screen is never drawn while the app is not active,
/// so the app switcher's snapshot never holds it.
///
/// iOS does not let an app draw over other apps, so this viewer lives inside Jarvis.
struct LiveScreenView: View {
    var viewer: LiveViewModel
    var timeline: CoreViewerTimeline
    var frames: ViewerFrameStore
    /// The owner is being asked something (a sheet is up over this view): nothing here may keep
    /// the display busy. The idle cursor pulses for as long as a run goes, which is as long as
    /// the question stays unanswered; UI tests (and VoiceOver) wait for the app to idle before
    /// each query, so the endless pulse under the sheet starved them. Treated like Reduce
    /// Motion (no pulse; a glide that is still under way finishes) until the question is gone.
    var holdStill: Bool = false
    /// The run has ended: what is shown is its replay, and nothing is live any more.
    var isOver: Bool = false
    /// The accessibility identifiers' prefix: `run.live` on the Run screen, `workflow.run.live` on
    /// a workflow's, `controller.live` on the controller screen (they can be in the tree at once).
    var identifierPrefix: String = "run.live"

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase
    /// The scrubber's state and texts, as the last replay call returned them.
    @State private var status: CoreReplayStatus?
    @State private var images = FrameImageCache()
    /// Bumped when the drawn scene stops needing frames, so `body` runs again and pauses the
    /// `TimelineView`.
    @State private var settleTick = 0
    /// This view is on screen (between `onAppear` and `onDisappear`).
    @State private var appeared = false
    /// This view, among those that show the same frames.
    @State private var id = UUID()
    /// The phone screen's size in points (the scene maps into it); zero until laid out.
    @State private var screenArea = CGSize.zero

    var body: some View {
        VStack(spacing: Theme.gap) {
            TextAndTrailing(alignment: .firstTextBaseline) {
                Text("Live view")
                    .font(Theme.sectionLabel)
                    .foregroundStyle(Theme.textSoft)
                    .accessibilityAddTraits(.isHeader)
            } trailing: {
                Text(timeline.currentScreen?.displayName ?? "")
                    .font(Theme.monoSmall)
                    .foregroundStyle(Theme.textTertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .padding(.horizontal, 6)

            // Also when a picture is ready (`images`).
            let paused = isPaused(settleTick &+ images.ready)
            TimelineView(.animation(minimumInterval: nil, paused: paused)) { context in
                // A paused schedule may hand an old date: draw the present.
                let now = paused ? Self.now() : context.date.timeIntervalSinceReferenceDate
                // The one FFI call of this frame (the wireframe comes from the cache).
                let scene = viewer.scene(CoreSceneQuery(nowMs: now * 1_000, reduceMotion: reduceMotion || holdStill,
                                                       viewWidth: Double(screenArea.width), viewHeight: Double(screenArea.height)))
                let screen = viewer.screen(id: scene?.screenId)
                PhoneScreen(
                    scene: scene,
                    screen: screen,
                    step: timeline.step(number: scene?.stepNumber),
                    tone: Self.color(scene?.tone),
                    // Never the real screen while the app is not active (app switcher).
                    image: scenePhase == .active ? images.image(for: viewer.frameKey(for: screen?.info), in: frames) : nil,
                    now: now,
                    reduceMotion: reduceMotion || holdStill,
                    area: $screenArea,
                    identifierPrefix: identifierPrefix
                )
                .onChange(of: scene?.needsFrames ?? false) { _, needs in
                    if !needs { settleTick &+= 1 }
                }
                .onChange(of: ReplayMark(scene)) { _, _ in
                    // Playback moved on, or steps arrived: the labels follow.
                    status = viewer.replayStatus()
                }
            }
            .frame(maxWidth: .infinity)

            controls
        }
        .padding(EdgeInsets(top: 14, leading: 10, bottom: 10, trailing: 10))
        .card(fill: Theme.well)
        .onAppear {
            status = viewer.replay(.reset, nowMs: Self.nowMs(), reduceMotion: reduceMotion)
            appeared = true
            reportShown()
        }
        .onDisappear {
            appeared = false
            reportShown()
        }
        .onChange(of: scenePhase) { _, _ in reportShown() }
        .onChange(of: timeline.taskId) { _, _ in
            // A new run: follow it live, whatever the last replay was doing.
            status = viewer.replay(.reset, nowMs: Self.nowMs(), reduceMotion: reduceMotion)
        }
    }

    private static func now() -> Double { Date().timeIntervalSinceReferenceDate }

    /// The core's clock: milliseconds.
    private static func nowMs() -> Double { now() * 1_000 }

    /// Whether the `TimelineView` is paused: nothing moves, or the app is not active.
    /// `tick` only makes `body` depend on `settleTick`.
    private func isPaused(_ tick: Int) -> Bool {
        guard scenePhase == .active else { return true }
        return !viewer.needsFrames(nowMs: Self.nowMs(), reduceMotion: reduceMotion || holdStill)
    }

    /// Tells the frame store whether this Live view is on screen (a run that ends unwatched
    /// drops its real-screen frames).
    private func reportShown() {
        frames.show(appeared && scenePhase == .active, by: id)
    }

    /// The caption dot's colour: acting, failed, waiting on the owner, done.
    private static func color(_ tone: CoreSceneTone?) -> Color {
        guard let tone else { return Theme.textTertiary }
        switch tone {
        case .acting: return Theme.tally
        case .waiting: return Theme.warning
        case .error: return Theme.error
        case .success: return Theme.connected
        case .neutral: return Theme.textTertiary
        }
    }

    // MARK: Replay controls

    /// A scrubber control; its returned state drives the labels.
    private func replay(_ action: CoreReplayAction) {
        status = viewer.replay(action, nowMs: Self.nowMs(), reduceMotion: reduceMotion)
    }

    private var positionText: String {
        let text = status?.positionText ?? "No steps yet"
        let live = "Live · "
        return isOver && text.hasPrefix(live) ? String(text.dropFirst(live.count)) : text
    }

    private var controls: some View {
        let count = timeline.steps.count
        let hasSteps = count > 0
        let playing = status?.playing ?? false
        return VStack(spacing: Theme.gapSmall) {
            HStack(spacing: Theme.gapSmall) {
                controlButton(.stepBack, label: "Previous step", identifier: "\(identifierPrefix).back", disabled: !hasSteps) {
                    replay(.stepBack)
                }
                controlButton(playing ? .pause : .play, label: playing ? "Pause replay" : "Play replay",
                              identifier: "\(identifierPrefix).play", disabled: !hasSteps) {
                    replay(.togglePlay)
                }
                controlButton(.stepForward, label: "Next step", identifier: "\(identifierPrefix).forward", disabled: !hasSteps) {
                    replay(.stepForward)
                }
                Slider(
                    value: Binding(
                        get: { status?.fraction ?? 1 },
                        set: { replay(.scrubFraction(fraction: $0)) }
                    ),
                    in: 0...1
                )
                .tint(Theme.tally)
                .disabled(count < 2)
                .accessibilityLabel("Replay position")
                .accessibilityValue(positionText)
                .accessibilityIdentifier("\(identifierPrefix).scrubber")
            }
            TextAndTrailing {
                Text(positionText)
                    .font(Theme.monoSmall)
                    .foregroundStyle(Theme.textTertiary)
                    .accessibilityHidden(true)
            } trailing: {
                HStack(spacing: Theme.gapSmall) {
                    speedButton
                    liveChip
                }
            }
            .padding(.leading, 6)
        }
    }

    private func controlButton(_ icon: JarvisIcon, label: String, identifier: String, disabled: Bool,
                               action: @escaping @MainActor () -> Void) -> some View {
        Button(action: action) {
            Image.decorative(icon, size: Theme.iconStandard)
                .foregroundStyle(disabled ? Theme.textUnavailable : Theme.textPrimary)
                .frame(width: Theme.minTarget, height: Theme.minTarget)
                .modifier(Bezeled(fill: Theme.secondaryFill, radius: Theme.radiusElement, stroke: Theme.controlBezel))
                .contentShape(RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous))
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .accessibilityLabel(label)
        .accessibilityIdentifier(identifier)
    }

    private var speedButton: some View {
        let title = status?.speedTitle ?? "1×"
        return Button {
            replay(.nextSpeed)
        } label: {
            Text(title)
                .font(Theme.mono.weight(.semibold))
                .foregroundStyle(Theme.textPrimary)
                .padding(.horizontal, 10)
                .frame(minWidth: Theme.minTarget, minHeight: 28)
                .modifier(Bezeled(fill: Theme.raised, radius: Theme.radiusChip))
                .frame(minHeight: Theme.minTarget)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Replay speed")
        .accessibilityValue(title)
        .accessibilityIdentifier("\(identifierPrefix).speed")
    }

    /// Back to what Jarvis does now; once the run is over, to its end. The accent only while
    /// something is live.
    private var liveChip: some View {
        let following = status?.following ?? true
        let live = following && !isOver
        return Button {
            replay(.goLive)
        } label: {
            HStack(spacing: 6) {
                if !isOver { StatusDot(color: live ? Theme.tally : Theme.textTertiary) }
                Text(isOver ? "End" : "Live").font(Theme.meta.weight(.semibold))
            }
            .foregroundStyle(following ? Theme.textPrimary : Theme.textSecondary)
            .padding(.horizontal, 10)
            .frame(minWidth: Theme.minTarget, minHeight: 28)
            .modifier(Bezeled(fill: live ? Theme.tally.opacity(0.16) : Theme.raised, radius: Theme.radiusChip,
                              stroke: live ? Theme.tally.opacity(0.5) : Theme.bezel))
            .frame(minHeight: Theme.minTarget)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isOver ? "Go to the end" : "Follow live")
        .accessibilityAddTraits(following ? .isSelected : [])
        .accessibilityIdentifier("\(identifierPrefix).followLive")
    }
}

/// What of the drawn scene the replay labels depend on (refreshed when it changes).
private struct ReplayMark: Equatable {
    var current: UInt32?
    var following: Bool
    var playing: Bool
    var count: UInt32

    init(_ scene: CoreLiveScene?) {
        current = scene?.replayCurrent
        following = scene?.following ?? true
        playing = scene?.playing ?? false
        count = scene?.positionCount ?? 0
    }
}

// MARK: - The phone

/// The phone-shaped screen: backdrop, target outline, gesture marks, cursor and caption.
/// One accessibility element whose value is the caption. Draws only the scene's values
/// (view points); nothing at all when the scene could not be had.
private struct PhoneScreen: View {
    var scene: CoreLiveScene?
    /// The backdrop's screen with its wireframe.
    var screen: CoreViewerScreen?
    /// The step shown.
    var step: CoreViewerStep?
    var tone: Color
    var image: UIImage?
    var now: Double
    var reduceMotion: Bool
    /// Reports the screen's size in points (what the scene maps into).
    @Binding var area: CGSize
    var identifierPrefix: String

    @Environment(\.dynamicTypeSize) private var textSize

    /// The screen's aspect ratio (an iPhone in portrait until there is a scene).
    private var displayAspect: Double { scene?.displayAspect ?? 393.0 / 852.0 }

    private var caption: some View {
        CaptionPill(text: OwnerText.caption(scene?.caption ?? ""), tone: tone, pulsing: scene?.isIdle ?? false, identifierPrefix: identifierPrefix)
    }

    var body: some View {
        VStack(spacing: Theme.gapSmall) {
            phone
            // Large text would cover the small phone: the caption goes under it.
            if textSize.isAccessibilitySize { caption }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Live view")
        .accessibilityValue(scene?.accessibilityValue ?? "")
        // VoiceOver looks at the value now and then while it stands here.
        .accessibilityAddTraits(.updatesFrequently)
        .accessibilityIdentifier(identifierPrefix)
    }

    private var phone: some View {
        ZStack(alignment: .bottom) {
            GeometryReader { proxy in
                ZStack(alignment: .topLeading) {
                    Theme.ground
                    if let scene, scene.scale > 0 {
                        backdrop(scene)
                        targetOutline(scene)
                        gestureMarks(scene)
                        // On the locked screen there is nothing to point at.
                        if screen?.info.source != .locked { cursor(scene, width: proxy.size.width) }
                    }
                }
                .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
                .onAppear { area = proxy.size }
                .onChange(of: proxy.size) { _, size in area = size }
            }
            .clipShape(RoundedRectangle(cornerRadius: Theme.viewerScreenRadius, style: .continuous))

            if !textSize.isAccessibilitySize { caption.padding(Theme.gapSmall) }
        }
        .aspectRatio(CGFloat(displayAspect), contentMode: .fit)
        .padding(Theme.viewerBezel)
        .background(RoundedRectangle(cornerRadius: Theme.viewerOuterRadius, style: .continuous).fill(Theme.raisedHigh))
        .overlay(
            RoundedRectangle(cornerRadius: Theme.viewerOuterRadius, style: .continuous)
                .strokeBorder(Theme.controlBezel, lineWidth: Theme.bezelWidth)
        )
        .frame(maxHeight: Theme.viewerMaxHeight)
        // Words on the picture belong to the picture: they grow a little, not over it.
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    // MARK: Backdrop

    @ViewBuilder private func backdrop(_ scene: CoreLiveScene) -> some View {
        let content = scene.content.cgRect
        if let image {
            // Aspect-fit in the screen's rect: never stretched.
            Image(uiImage: image)
                .resizable()
                .interpolation(.medium)
                .scaledToFit()
                .frame(width: content.width, height: content.height)
                .position(x: content.midX, y: content.midY)
        } else if screen?.info.source == .locked {
            VStack(spacing: Theme.gapSmall) {
                Image.decorative(.lock, size: Theme.iconDisplay)
                Text("Locked").font(Theme.meta.weight(.semibold))
            }
            .foregroundStyle(Theme.textTertiary)
            .position(x: content.midX, y: content.midY)
        } else if let elements = screen?.elements, !elements.isEmpty {
            WireframeCanvas(elements: elements, placement: scene.placement).equatable()
            if screen?.info.fromText == true {
                // The runner's text format is forgeable by on-screen text: say where the
                // layout came from.
                Text(ApprovalPreview.textLayoutBadge)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .position(x: content.midX, y: content.minY + 14)
                    .accessibilityHidden(true)
            }
        }
    }

    // MARK: Target and gesture marks

    @ViewBuilder private func targetOutline(_ scene: CoreLiveScene) -> some View {
        if let rect = scene.targetInView {
            let color = step?.state.isFailed == true ? Theme.error : Theme.tally
            let arrived = scene.phase != .gliding
            let r = rect.cgRect.insetBy(dx: -3, dy: -3)
            RoundedRectangle(cornerRadius: Theme.radiusInner, style: .continuous)
                .fill(color.opacity(arrived ? 0.14 : 0.06))
                .overlay(
                    RoundedRectangle(cornerRadius: Theme.radiusInner, style: .continuous)
                        .strokeBorder(color.opacity(arrived ? 1 : 0.5), lineWidth: 2)
                )
                .frame(width: r.width, height: r.height)
                .position(x: r.midX, y: r.midY)
                .accessibilityHidden(true)
        }
    }

    @ViewBuilder private func gestureMarks(_ scene: CoreLiveScene) -> some View {
        if let step {
            let at = scene.cursorInView.cgPoint
            switch step.gesture {
            case .swipe:
                // The scene gives the trail while the finger drags and once it rests.
                if let start = scene.trailStart?.cgPoint, let end = scene.trailEnd?.cgPoint {
                    Path { path in
                        path.move(to: start)
                        path.addLine(to: end)
                    }
                    .stroke(Theme.tally.opacity(0.45), style: StrokeStyle(lineWidth: Theme.swipeTrailWidth, lineCap: .round))
                    Circle()
                        .fill(Theme.tally.opacity(0.6))
                        .frame(width: Theme.swipeTrailWidth, height: Theme.swipeTrailWidth)
                        .position(start)
                }
            case .tap:
                if scene.phase == .pressing {
                    let progress = CGFloat(scene.progress)
                    // Reduce Motion: a fading ring of fixed size instead of an expanding one.
                    let diameter = reduceMotion
                        ? Theme.rippleStart + Theme.rippleGrowth / 2
                        : Theme.rippleStart + Theme.rippleGrowth * progress
                    Circle()
                        .stroke(Theme.tally.opacity(Double(1 - progress)), lineWidth: 2.5)
                        .frame(width: diameter, height: diameter)
                        .position(at)
                    Circle()
                        .fill(Theme.tally.opacity(0.5))
                        .frame(width: Theme.rippleStart * 0.7, height: Theme.rippleStart * 0.7)
                        .position(at)
                }
            case .longPress:
                if scene.phase == .pressing {
                    ZStack {
                        Circle()
                            .stroke(Theme.tally.opacity(0.25), lineWidth: 3)
                        Circle()
                            .trim(from: 0, to: CGFloat(scene.progress))
                            .stroke(Theme.tally, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                    }
                    .frame(width: Theme.pressRing, height: Theme.pressRing)
                    .position(at)
                }
            case .typeText, .key, .launch, .openUrl, .wait, .unknown:
                EmptyView()
            }
        }
    }

    // MARK: Cursor

    private func cursor(_ scene: CoreLiveScene, width: CGFloat) -> some View {
        let tip = scene.cursorInView.cgPoint
        return CursorPointer(pressed: scene.pressed, idle: scene.isIdle, now: now, reduceMotion: reduceMotion,
                             nameOnLeft: tip.x > width - Theme.cursorRoom)
            .fixedSize()
            .offset(x: tip.x, y: tip.y)
            .accessibilityIdentifier("\(identifierPrefix).cursor")
    }
}

/// The wireframe backdrop: one rounded rectangle per shown element, tinted by kind, with its
/// label when there is room.
///
/// The cursor moves over it at every display frame; the outline is the same for as long as the
/// screen is, and with some hundred texts it is the expensive part. So it is drawn again only when
/// another screen is shown or the view has another size.
private struct WireframeCanvas: View, Equatable {
    let elements: [CoreViewerElement]
    let placement: ScreenPlacement

    nonisolated static func == (a: Self, b: Self) -> Bool { a.placement == b.placement && a.elements == b.elements }

    var body: some View {
        Canvas { context, _ in
            for element in elements {
                guard let mapped = placement.viewRect(element.frame) else { continue }
                let rect = mapped.cgRect
                guard rect.width >= 1, rect.height >= 1 else { continue }
                let style = WireframeStyle(kind: element.kind)
                let radius = min(Theme.radiusInner, min(rect.width, rect.height) / 3)
                let shape = Path(roundedRect: rect, cornerRadius: radius, style: .continuous)
                if style.fillOpacity > 0 {
                    context.fill(shape, with: .color(style.color.opacity(style.fillOpacity)))
                }
                if style.strokeOpacity > 0 {
                    context.stroke(shape, with: .color(style.color.opacity(style.strokeOpacity)), lineWidth: 0.75)
                }
                context.drawLabel(of: element, in: rect)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

extension GraphicsContext {
    /// An element's words in its box, when there is room for them: smaller where they do not fit,
    /// cut where the box is wide enough to be read all the same, and none in a narrow box ("W…"
    /// says nothing).
    func drawLabel(of element: CoreViewerElement, in rect: CGRect) {
        guard let label = element.label, element.kind != .container, rect.height >= 8, rect.width >= 20 else { return }
        func text(_ size: CGFloat) -> Text {
            Text(label)
                .font(.system(size: size, weight: element.kind == .text ? .regular : .medium))
                .foregroundStyle(element.kind == .text ? Theme.textSecondary : Theme.textSoft)
        }
        func width(_ size: CGFloat) -> CGFloat {
            resolve(text(size)).measure(in: CGSize(width: CGFloat.greatestFiniteMagnitude, height: rect.height)).width
        }
        let side = min(4, rect.width / 4)
        let room = rect.width - 2 * side
        var size = min(Theme.wireframeLabelMax, max(Theme.wireframeLabelMin, rect.height * 0.5))
        let needed = width(size)
        if needed > room {
            size = max(Theme.wireframeLabelMin, size * room / needed)
            guard width(size) <= room || room >= Theme.wireframeCutWidth else { return }
        }
        draw(text(size), in: rect.insetBy(dx: side, dy: max(0, (rect.height - size * 1.4) / 2)))
    }
}

/// How each kind of element is drawn on the wireframe (also the approval sheet's).
struct WireframeStyle {
    var color: Color
    var fillOpacity: Double
    var strokeOpacity: Double

    init(kind: CoreViewerElementKind) {
        switch kind {
        case .control: self.init(color: Theme.textSoft, fillOpacity: 0.10, strokeOpacity: 0.30)
        case .input: self.init(color: Theme.textPrimary, fillOpacity: 0.06, strokeOpacity: 0.45)
        case .text: self.init(color: Theme.textSoft, fillOpacity: 0, strokeOpacity: 0)
        case .image: self.init(color: Theme.textTertiary, fillOpacity: 0.14, strokeOpacity: 0.2)
        case .container: self.init(color: Theme.textPrimary, fillOpacity: 0.025, strokeOpacity: 0.08)
        case .alert: self.init(color: Theme.warning, fillOpacity: 0.08, strokeOpacity: 0.35)
        case .keyboard: self.init(color: Theme.textTertiary, fillOpacity: 0.12, strokeOpacity: 0.15)
        }
    }

    init(color: Color, fillOpacity: Double, strokeOpacity: Double) {
        self.color = color
        self.fillOpacity = fillOpacity
        self.strokeOpacity = strokeOpacity
    }
}

/// An arrow pointer with a "Jarvis" name tag, like a multiplayer cursor. Its top-left corner
/// is the arrow's tip.
private struct CursorPointer: View {
    var pressed: Bool
    var idle: Bool
    var now: Double
    var reduceMotion: Bool
    /// Near the right edge the name would be cut off.
    var nameOnLeft: Bool

    private static let arrow = CGSize(width: Theme.cursorHeight * 0.64, height: Theme.cursorHeight)

    /// The idle pulse (1.4 s, like the status dot); none under Reduce Motion.
    private var pulse: Double {
        guard idle, !reduceMotion else { return 1 }
        return 0.8 + 0.2 * cos(now * 2 * Double.pi / Theme.pulsePeriod)
    }

    var body: some View {
        PointerArrow()
            .fill(Theme.tally)
            .overlay(PointerArrow().stroke(Theme.textPrimary, style: StrokeStyle(lineWidth: 1.5, lineJoin: .round)))
            .frame(width: Self.arrow.width, height: Self.arrow.height)
            .overlay(alignment: .topLeading) {
                name.alignmentGuide(.leading) { nameOnLeft ? $0.width + 1 : -(Self.arrow.width + 1) }
            }
            .scaleEffect(pressed ? 0.88 : 1, anchor: .topLeading)
            .opacity(pulse)
    }

    private var name: some View {
        Text("Jarvis")
            .font(Theme.cursorTagFont)
            .foregroundStyle(Theme.primaryText)
            .fixedSize()
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(Capsule().fill(Theme.tally))
            .padding(.top, Theme.cursorHeight * 0.7)
    }
}

/// The classic arrow pointer, tip at the top-left of its rectangle.
private struct PointerArrow: Shape {
    func path(in rect: CGRect) -> Path {
        // Drawn on a 12.6 × 19.6 grid, scaled to the rectangle.
        let sx = rect.width / 12.6
        let sy = rect.height / 19.6
        func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: rect.minX + x * sx, y: rect.minY + y * sy) }
        var path = Path()
        path.move(to: p(0, 0))
        path.addLine(to: p(0, 16.5))
        path.addLine(to: p(4.2, 12.6))
        path.addLine(to: p(7.0, 19.6))
        path.addLine(to: p(9.8, 18.4))
        path.addLine(to: p(7.1, 11.6))
        path.addLine(to: p(12.6, 11.6))
        path.closeSubpath()
        return path
    }
}

/// The caption at the bottom of the screen: a status dot and what Jarvis does.
private struct CaptionPill: View {
    var text: String
    var tone: Color
    var pulsing: Bool
    var identifierPrefix: String
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        HStack(spacing: 6) {
            StatusDot(color: tone, pulsing: pulsing)
            Text(text)
                .font(Theme.meta.weight(.semibold))
                .foregroundStyle(Theme.textPrimary)
                .lineLimit(textSize.isAccessibilitySize ? nil : 2)
                .multilineTextAlignment(.leading)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(RoundedRectangle(cornerRadius: Theme.radiusField, style: .continuous).fill(Theme.raised.opacity(0.94)))
        .overlay(
            RoundedRectangle(cornerRadius: Theme.radiusField, style: .continuous)
                .strokeBorder(Theme.bezel, lineWidth: Theme.bezelWidth)
        )
        .accessibilityIdentifier("\(identifierPrefix).caption")
    }
}

/// The decoded image of the frame being shown: decoded once per frame key, away from the main
/// thread (a picture of the whole screen takes longer than several display frames) and at the
/// size it is drawn at, which takes a quarter of the memory. Until the new picture is ready the
/// one before stays. A frame that is no longer in the store is not shown.
@MainActor
@Observable
final class FrameImageCache {
    /// Counts the pictures that became ready: who reads it is drawn again then.
    private(set) var ready = 0
    @ObservationIgnored private var shown: (key: ViewerFrameKey, image: UIImage)?
    /// The frame asked for last.
    @ObservationIgnored private var wanted: ViewerFrameKey?

    /// Pixels the longer side is drawn at, at most: `Theme.viewerMaxHeight` at three pixels a
    /// point.
    private static let longestSide = Theme.viewerMaxHeight * 3

    func image(for key: ViewerFrameKey?, in store: ViewerFrameStore) -> UIImage? {
        guard let key, let frame = store.frame(for: key) else {
            wanted = nil
            shown = nil
            return nil
        }
        if wanted != key {
            wanted = key
            decode(frame.data, for: key, in: store)
        }
        guard let shown, store.frame(for: shown.key) != nil else { return nil }
        return shown.image
    }

    private func decode(_ data: Data, for key: ViewerFrameKey, in store: ViewerFrameStore) {
        Task {
            let image = await Self.decoded(data)
            // Another one is wanted by now, or this one may not be shown any more.
            guard wanted == key else { return }
            shown = image.flatMap { store.frame(for: key) == nil ? nil : (key, $0) }
            ready &+= 1
        }
    }

    private nonisolated static func decoded(_ data: Data) async -> UIImage? {
        guard let image = UIImage(data: data) else { return nil }
        let longest = max(image.size.width, image.size.height)
        guard longest > 0 else { return nil }
        let scale = min(1, await longestSide / longest)
        return await image.byPreparingThumbnail(ofSize: CGSize(width: image.size.width * scale, height: image.size.height * scale))
    }
}

private extension Rect {
    var cgRect: CGRect { CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height)) }
}

private extension Point {
    var cgPoint: CGPoint { CGPoint(x: CGFloat(x), y: CGFloat(y)) }
}
