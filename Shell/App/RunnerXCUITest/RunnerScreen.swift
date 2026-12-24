import UIKit
import JarvisKit

/// What the runner's own app shows: that it runs, what to do, and a way back to Jarvis. The app
/// around a UI-test bundle is Xcode's and shows an empty screen, so this puts a window over it.
@MainActor
final class RunnerScreen {
    /// A touch on "Open Jarvis".
    var openJarvis: () -> Void {
        get { controller.openJarvis }
        set { controller.openJarvis = newValue }
    }

    /// What is on the screen (the UI test reads it).
    var view: UIView { controller.view }

    private let controller = RunnerScreenController()
    private var window: UIWindow?
    private var observers: [any NSObjectProtocol] = []

    init() {
        // Started in the background (Xcode does), the app has no scene until the owner opens it;
        // made while the app is still opening, it has none yet.
        observers = [UIScene.willEnterForegroundNotification, UIScene.didActivateNotification].map { name in
            let inFront = name == UIScene.didActivateNotification
            return NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                // Read by scripts/runner-alone-sim.sh.
                if inFront { NSLog("JarvisRunner: its screen is in front") }
                MainActor.assumeIsolated { self?.attach() }
            }
        }
        attach()
    }

    func show(_ state: RunnerHost.State) {
        controller.show(state)
        attach()
    }

    private func attach() {
        let scene = UIApplication.ifThere?.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        guard let scene, window?.windowScene !== scene else { return }
        let window = UIWindow(windowScene: scene)
        window.windowLevel = .normal + 1 // over the empty window of Xcode's app
        window.overrideUserInterfaceStyle = .dark
        window.rootViewController = controller
        window.makeKeyAndVisible()
        self.window = window
    }
}

extension UIApplication {
    /// `UIApplication.shared`, or `nil` as long as UIKit has not made it: the code of a test
    /// bundle can run that early.
    static var ifThere: UIApplication? {
        UIApplication.perform(NSSelectorFromString("sharedApplication"))?.takeUnretainedValue() as? UIApplication
    }
}

/// The one screen: a title, a sentence and the button. Text grows with the owner's text size
/// and scrolls when it no longer fits.
@MainActor
private final class RunnerScreenController: UIViewController {
    var openJarvis: () -> Void = {}

    private let titleLabel = UILabel()
    private let explanationLabel = UILabel()
    private let button = UIButton(configuration: .borderedProminent())
    private var state = RunnerHost.State.starting

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black

        titleLabel.font = .preferredFont(forTextStyle: .title1)
        titleLabel.textColor = .white
        titleLabel.accessibilityTraits = .header
        titleLabel.accessibilityIdentifier = "runner.title"
        explanationLabel.font = .preferredFont(forTextStyle: .body)
        explanationLabel.textColor = .lightGray
        explanationLabel.accessibilityIdentifier = "runner.explanation"
        for label in [titleLabel, explanationLabel] {
            label.numberOfLines = 0
            label.textAlignment = .center
            label.adjustsFontForContentSizeCategory = true
        }
        button.configuration?.title = "Open Jarvis"
        button.configuration?.buttonSize = .large
        button.accessibilityIdentifier = "runner.openJarvis"
        button.addAction(UIAction { [weak self] _ in self?.openJarvis() }, for: .primaryActionTriggered)

        let stack = UIStackView(arrangedSubviews: [titleLabel, explanationLabel, button])
        stack.axis = .vertical
        stack.alignment = .center
        stack.spacing = 20
        stack.translatesAutoresizingMaskIntoConstraints = false
        let scroll = UIScrollView()
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(stack)
        view.addSubview(scroll)
        let content = scroll.contentLayoutGuide
        let frame = scroll.frameLayoutGuide
        // As high as the screen when the text fits, higher only when it does not.
        let height = content.heightAnchor.constraint(equalTo: frame.heightAnchor)
        height.priority = .defaultLow
        NSLayoutConstraint.activate([
            height,
            scroll.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            content.widthAnchor.constraint(equalTo: frame.widthAnchor),
            content.heightAnchor.constraint(greaterThanOrEqualTo: frame.heightAnchor),
            stack.centerYAnchor.constraint(equalTo: content.centerYAnchor),
            stack.topAnchor.constraint(greaterThanOrEqualTo: content.topAnchor, constant: 24),
            stack.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 28),
            stack.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -28),
        ])
        show(state)
    }

    func show(_ state: RunnerHost.State) {
        self.state = state
        guard isViewLoaded else { return }
        titleLabel.text = state.title
        explanationLabel.text = state.explanation
        button.isEnabled = state.canOpenJarvis
    }
}
