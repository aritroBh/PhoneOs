import SwiftUI

/// Over the end of every page for some seconds: the last change of a setting came to nothing,
/// because iOS did not confirm the owner. It takes no room, so what was touched stays under the
/// finger.
struct RefusedChange: View {
    @EnvironmentObject private var model: AppModel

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
            // Above the tab bar.
            .padding(.bottom, 72)
            .allowsHitTesting(false)
            .accessibilityIdentifier("settings.refused")
            .task {
                announce(why)
                guard !model.launch.gallery.isPictured else { return }
                try? await Task.sleep(for: .seconds(6))
                if !Task.isCancelled { model.refusalWasShown() }
            }
        }
    }
}
