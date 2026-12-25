import SwiftUI
import JarvisKit

/// On Ask: a device was let in, or may do more. It goes when the owner has looked at Remote
/// control some hours later, or has removed the device (`RemoteControlService.hasDeviceNews`).
struct DeviceNewsCard: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        if model.remoteDeviceNews {
            VStack(alignment: .leading, spacing: Theme.gapSmall) {
                Label {
                    Text(RemoteControlService.deviceNewsText).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image.decorative(.warning, size: Theme.iconStandard)
                }
                .foregroundStyle(Theme.textPrimary)
                .accessibilityIdentifier("ask.deviceNews.text")
                NavigationLink("Open Remote control") { RemoteControlView() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("ask.deviceNews.open")
            }
            .padding(Theme.gap)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card(fill: Theme.warningFill, radius: Theme.radiusElement)
        }
    }
}
