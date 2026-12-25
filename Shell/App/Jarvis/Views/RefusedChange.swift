import SwiftUI

/// Over the end of every page for some seconds: the last change of a setting came to nothing,
/// because iOS did not confirm the owner. It takes no room, so what was touched stays under the
/// finger. A sheet lies over the page below it, so one with settings on it has its own
/// (`saysRefusedChanges`).
struct RefusedChange: View {
    @EnvironmentObject private var model: AppModel
    /// Above the tab bar.
    var bottom: CGFloat = 72

    var body: some View {
        if let why = model.settingsRefused {
            Label {
                Text(why).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
            } icon: {
                Image.decorative(.error, size: Theme.iconStandard)
            }
            .foregroundStyle(Theme.errorText)
            .padding(Theme.gap)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card(fill: Theme.raisedHigh, radius: Theme.radiusElement)
            .padding(.horizontal, Theme.gutter)
            .padding(.bottom, bottom)
            .allowsHitTesting(false)
            .accessibilityIdentifier("settings.refused")
        }
    }
}

extension View {
    /// For the content of a sheet in which settings can be changed.
    func saysRefusedChanges() -> some View { overlay(alignment: .bottom) { RefusedChange(bottom: Theme.gap) } }
}
