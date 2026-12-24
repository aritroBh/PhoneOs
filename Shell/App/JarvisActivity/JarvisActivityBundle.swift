import SwiftUI
import WidgetKit

/// Everything Jarvis shows outside its app: the Live Activity of a run, the countdown of a timer,
/// the controls for Control Centre and the Action Button, and the Lock Screen widget.
@main
struct JarvisActivityBundle: WidgetBundle {
    var body: some Widget {
        RunLiveActivity()
        TimerLiveActivity()
        AskWidget()
        AskControl()
        TalkControl()
    }
}
