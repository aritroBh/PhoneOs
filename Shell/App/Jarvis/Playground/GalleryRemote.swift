import UIKit
import JarvisKit

/// The app's side of the screen gallery's signals (`GallerySignal`): it shows itself in another
/// look, or scrolls what is in front, and says when it has. Only after a start with
/// `-jarvis-gallery` (`GalleryStates`).
@MainActor
enum GalleryRemote {
    /// Of a page, how much the next picture moves on: the rest is on both, so that nothing falls
    /// between two pictures.
    private static let step: CGFloat = 0.8

    static func listen() {
        // Sheets and pages come up at once. A picture needs none of the movement, and the test
        // would wait for its end every time.
        UIView.setAnimationsEnabled(false)
        GallerySignal.listen(for: GallerySignal.requests) { request in
            switch request {
            case .normal: show(.large)
            case .largestText: show(.accessibilityExtraExtraExtraLarge)
            case .boldContrast: show(.large, weight: .bold, contrast: .high)
            case .top: scroll { _, first, _ in first }
            case .next: scroll { now, _, visible in now + visible * step }
            case .done, .end: break
            }
        }
    }

    /// Sets text size, Bold Text and Increase Contrast for this app's window scenes, as the
    /// phone's settings do for all apps; sheets and covers take them from the scene.
    private static func show(_ size: UIContentSizeCategory, weight: UILegibilityWeight = .regular,
                             contrast: UIAccessibilityContrast = .normal) {
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            scene.traitOverrides.preferredContentSizeCategory = size
            scene.traitOverrides.legibilityWeight = weight
            scene.traitOverrides.accessibilityContrast = contrast
        }
        // Every text is laid out anew, and that takes a few frames. (The test takes pictures
        // until two are the same; this only spares it the first ones.)
        answer(.done, after: .milliseconds(200))
    }

    /// Scrolls the page in front to where `target` says, given where it stands, its top and how
    /// much of it can be seen. Says `end` when that is where it stands.
    private static func scroll(to target: (_ now: CGFloat, _ first: CGFloat, _ visible: CGFloat) -> CGFloat) {
        guard let page = frontPage else { return answer(.end) }
        let inset = page.adjustedContentInset
        let first = -inset.top
        let last = max(first, page.contentSize.height + inset.bottom - page.bounds.height)
        let now = page.contentOffset.y
        let wanted = min(last, max(first, target(now, first, page.bounds.height - inset.top - inset.bottom)))
        // Less than a point is rounding.
        guard abs(wanted - now) >= 1 else { return answer(.end) }
        page.setContentOffset(CGPoint(x: page.contentOffset.x, y: wanted), animated: false)
        answer(.done, after: .milliseconds(50))
    }

    private static func answer(_ signal: GallerySignal, after delay: Duration = .zero) {
        Task {
            try? await Task.sleep(for: delay)
            signal.post()
        }
    }

    /// The largest scroll view of what lies on top of everything else: a sheet, a cover, or the
    /// screen itself.
    private static var frontPage: UIScrollView? {
        let roots = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
            .filter { !$0.isHidden }.compactMap(\.rootViewController)
        let fronts = roots.compactMap { root in Array(sequence(first: root, next: \.presentedViewController)).last?.view }
        return fronts.flatMap(pages(in:)).max { area($0) < area($1) }
    }

    private static func pages(in view: UIView) -> [UIScrollView] {
        guard !view.isHidden, view.window != nil else { return [] }
        let inside = view.subviews.flatMap(pages(in:))
        // A text field of several lines is a scroll view too.
        guard let page = view as? UIScrollView, !(page is UITextView) else { return inside }
        return [page] + inside
    }

    private static func area(_ view: UIView) -> CGFloat { view.bounds.width * view.bounds.height }
}
