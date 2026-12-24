import SwiftUI

/// The rows of a list that grows with use. A long one makes its rows only when they come near
/// the screen, so thousands of them open as quickly as a screenful. A short one is made whole:
/// the page knows its height from the start, and whoever looks for a row further down
/// (VoiceOver's lists of headings and buttons, the UI tests) finds it without scrolling.
struct LongList<Rows: View>: View {
    var count: Int
    var spacing: CGFloat = 0
    @ViewBuilder var rows: Rows

    /// About three screens of rows.
    private static var short: Int { 20 }

    var body: some View {
        if count > Self.short {
            LazyVStack(alignment: .leading, spacing: spacing) { rows }
        } else {
            VStack(alignment: .leading, spacing: spacing) { rows }
        }
    }
}
