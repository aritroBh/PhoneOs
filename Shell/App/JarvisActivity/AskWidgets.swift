import AppIntents
import SwiftUI
import WidgetKit

/// "Ask Jarvis" for Control Centre, the Lock Screen's corners and the Action Button: opens
/// Jarvis on Ask, ready to type.
struct AskControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "jarvis.control.ask") {
            ControlWidgetButton(action: OpenAskIntent(.type)) {
                Label("Ask Jarvis", systemImage: JarvisIcon.ask.rawValue)
            }
        }
        .displayName("Ask Jarvis")
        .description("Opens Jarvis, ready to type.")
    }
}

/// Opens Jarvis listening, as if the mic button had been tapped. What it hears waits for the
/// owner's touch. Without the permission for the microphone it opens ready to type.
struct TalkControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "jarvis.control.talk") {
            ControlWidgetButton(action: OpenAskIntent(.talk)) {
                Label("Talk to Jarvis", systemImage: JarvisIcon.microphone.rawValue)
            }
        }
        .displayName("Talk to Jarvis")
        .description("Opens Jarvis, listening. You start the task with a tap.")
    }
}

/// "Ask Jarvis" under the clock.
struct AskWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "jarvis.widget.ask", provider: OneEntry()) { _ in
            AskWidgetView()
        }
        .configurationDisplayName("Ask Jarvis")
        .description("Opens Jarvis, ready to type.")
        .supportedFamilies([.accessoryCircular, .accessoryRectangular, .accessoryInline])
    }
}

/// The widget never changes: one entry, never reloaded.
private struct OneEntry: TimelineProvider {
    struct Entry: TimelineEntry {
        var date: Date
    }

    func placeholder(in context: Context) -> Entry { Entry(date: .now) }

    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(Entry(date: .now))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [Entry(date: .now)], policy: .never))
    }
}

private struct AskWidgetView: View {
    @Environment(\.widgetFamily) private var family

    var body: some View {
        Group {
            switch family {
            case .accessoryInline:
                Label("Ask Jarvis", systemImage: JarvisIcon.ask.rawValue)
            case .accessoryRectangular:
                HStack(spacing: Theme.gapSmall) {
                    Image.decorative(.ask, size: Theme.iconDisplay)
                    Text("Ask Jarvis").font(.headline)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            default:
                ZStack {
                    AccessoryWidgetBackground()
                    Image.decorative(.ask, size: Theme.iconDisplay)
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Ask Jarvis")
        // iOS hands the link to this widget's app; the scheme is not registered, so no page
        // and no other app can open it (JarvisKit's `AskEntry` reads it).
        .widgetURL(URL(string: "jarvis://\(AskTarget.type.rawValue)"))
        .containerBackground(for: .widget) { Color.clear }
    }
}
