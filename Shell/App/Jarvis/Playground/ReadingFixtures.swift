import SwiftUI
import UIKit

/// Pages that are hard to read, for `DirectTreeTests`: `-jarvis-playground-reading <page>`.
/// Playground only.
enum ReadingPage: String {
    /// A button inside 90 views, each inside the one before it: deeper than one request for the
    /// tree may go.
    case deep
    /// A table of 1000 rows, opened in its middle.
    case rows
    /// 700 lines of text in one view, as a long web page has them.
    case lines
    /// A button that stops the app for a minute.
    case hang

    static let current: ReadingPage? = {
        let arguments = ProcessInfo.processInfo.arguments
        guard let at = arguments.firstIndex(of: "-jarvis-playground-reading"), at + 1 < arguments.count else { return nil }
        return ReadingPage(rawValue: arguments[at + 1])
    }()
}

struct ReadingFixture: UIViewControllerRepresentable {
    let page: ReadingPage

    func makeUIViewController(context: Context) -> UIViewController {
        switch page {
        case .deep: DeepController()
        case .rows: RowsController(style: .plain)
        case .lines: LinesController()
        case .hang: HangController()
        }
    }

    func updateUIViewController(_ controller: UIViewController, context: Context) {}
}

private final class DeepController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        var parent: UIView = view
        for _ in 0..<90 {
            let next = UIView(frame: view.bounds)
            next.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            parent.addSubview(next)
            parent = next
        }
        let button = UIButton(configuration: .filled(), primaryAction: UIAction(title: "Not tapped") { action in
            (action.sender as? UIButton)?.configuration?.title = "Tapped"
        })
        button.accessibilityIdentifier = "deep.button"
        button.frame = CGRect(x: 40, y: 200, width: 240, height: 60)
        parent.addSubview(button)
    }
}

private final class RowsController: UITableViewController {
    private var isOpened = false

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "row")
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard !isOpened, view.window != nil else { return }
        isOpened = true
        tableView.scrollToRow(at: IndexPath(row: 500, section: 0), at: .middle, animated: false)
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { 1_000 }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: indexPath)
        var content = cell.defaultContentConfiguration()
        content.text = "Row \(indexPath.row)"
        cell.contentConfiguration = content
        return cell
    }
}

private final class LinesController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let scroll = UIScrollView(frame: view.bounds)
        scroll.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        let text = UIView(frame: CGRect(x: 0, y: 0, width: view.bounds.width, height: 700 * 30))
        for line in 0..<700 {
            let label = UILabel(frame: CGRect(x: 16, y: line * 30, width: 300, height: 30))
            label.text = "Line \(line)"
            text.addSubview(label)
        }
        scroll.addSubview(text)
        scroll.contentSize = text.bounds.size
        view.addSubview(scroll)
    }
}

private final class HangController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let button = UIButton(configuration: .filled(), primaryAction: UIAction(title: "Stop for a minute") { _ in
            // After the touch is over, or the touch itself would wait for it.
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { Thread.sleep(forTimeInterval: 60) }
        })
        button.accessibilityIdentifier = "reading.hang"
        button.frame = CGRect(x: 40, y: 200, width: 240, height: 60)
        view.addSubview(button)
    }
}
