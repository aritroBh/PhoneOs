//! The Live view without the words on the screen.
//!
//! A paired device may be allowed to watch the screen layout and not to see what Jarvis sees.
//! It gets the same stream with everything taken out that says what is on the screen or what
//! the task is about: labels, the names of apps, sites and tools, and what Jarvis typed. What
//! stays is where things are and what kind of thing each is, where Jarvis taps, the kind of
//! every action and how it went, and that Jarvis waits for the owner.
//!
//! It works on single deltas ([`ViewerDelta::without_words`]), so the phone keeps one encoder
//! for all devices: both streams have the same generations and sequence numbers, and a device
//! goes from one to the other with a snapshot.

use crate::delta::{DeltaBody, StepChange, ViewerDelta, OWN_STEP};
use crate::reducer::{link_caption, pointer_caption, role_name, role_named, type_caption};
use crate::wire::{
    Activity, Gesture, ScreenSource, StepState, ViewerElement, ViewerScreen, ViewerStep,
};
use jarvis_proto as p;

/// What stands for a name or a tag that is left out.
const UNNAMED: &str = "unknown";

impl ViewerDelta {
    /// This delta for a device that may watch the layout only.
    pub fn without_words(&self) -> ViewerDelta {
        ViewerDelta {
            generation: self.generation,
            seq: self.seq,
            body: body(&self.body),
        }
    }
}

fn body(b: &DeltaBody) -> DeltaBody {
    match b {
        DeltaBody::Reset {
            task_id,
            dropped_steps,
            current_screen_id,
            screen_size,
            activity: a,
        } => DeltaBody::Reset {
            task_id: task_id.clone(),
            dropped_steps: *dropped_steps,
            current_screen_id: *current_screen_id,
            screen_size: *screen_size,
            activity: activity(a),
        },
        DeltaBody::SnapshotSteps(steps) => {
            DeltaBody::SnapshotSteps(steps.iter().map(step).collect())
        }
        DeltaBody::StepAdded(s) => DeltaBody::StepAdded(step(s)),
        DeltaBody::StepReplaced(s) => DeltaBody::StepReplaced(step(s)),
        DeltaBody::StepChanged(c) => DeltaBody::StepChanged(StepChange {
            number: c.number,
            core_step: c.core_step,
            // The caption without words says the kind of the gesture, so it changes only with it.
            caption: c
                .gesture
                .as_ref()
                .zip(c.caption.as_ref())
                .map(|(g, said)| caption(g, said)),
            gesture: c.gesture.as_ref().map(gesture),
            target: c.target.as_ref().map(element),
            state: c.state.as_ref().map(state),
        }),
        DeltaBody::StepsDropped(n) => DeltaBody::StepsDropped(*n),
        DeltaBody::CurrentScreen(id) => DeltaBody::CurrentScreen(*id),
        DeltaBody::Screen(s) => DeltaBody::Screen(screen(s)),
        DeltaBody::Activity(a) => DeltaBody::Activity(activity(a)),
        DeltaBody::Unknown(_) => DeltaBody::Unknown(UNNAMED.to_owned()),
    }
}

pub(crate) fn step(s: &ViewerStep) -> ViewerStep {
    ViewerStep {
        number: s.number,
        core_step: s.core_step,
        screen_id: s.screen_id,
        gesture: gesture(&s.gesture),
        target: s.target.as_ref().map(element),
        caption: caption(&s.gesture, &s.caption),
        state: state(&s.state),
    }
}

pub(crate) fn screen(s: &ViewerScreen) -> ViewerScreen {
    ViewerScreen {
        id: s.id,
        size: s.size,
        app_name: None,
        bundle_id: String::new(),
        source: match &s.source {
            ScreenSource::Unknown(_) => ScreenSource::Unknown(UNNAMED.to_owned()),
            known => known.clone(),
        },
        elements: s.elements.iter().map(element).collect(),
        elements_truncated: s.elements_truncated,
        frame_key: None,
        focused_input_secure: s.focused_input_secure,
        withheld: s.withheld,
    }
}

pub(crate) fn activity(a: &Activity) -> Activity {
    match a {
        // Which tool says what the task is about.
        Activity::UsingTool(_) => Activity::UsingTool("a tool".to_owned()),
        // Not for what: a sign-in, Face ID, a purchase.
        Activity::NeedsOwner(_) => Activity::NeedsOwner(OWN_STEP.to_owned()),
        Activity::Unknown(_) => Activity::Unknown(UNNAMED.to_owned()),
        // The kind of action a question is about is one of a fixed list.
        Activity::WaitingForApproval(_)
        | Activity::Idle
        | Activity::Looking
        | Activity::Thinking
        | Activity::Acting
        | Activity::WaitingForAnswer
        | Activity::Locked
        | Activity::Finished(_) => a.clone(),
    }
}

fn element(e: &ViewerElement) -> ViewerElement {
    ViewerElement {
        frame: e.frame,
        // On a screen read from the runner's text an unknown role can be a word of the screen.
        role: match role_named(&e.role) {
            p::Role::Other(_) => role_name(&p::Role::Other(String::new())),
            known => role_name(&known),
        },
        kind: e.kind,
        label: None,
        secure: e.secure,
        depth: e.depth,
    }
}

fn gesture(g: &Gesture) -> Gesture {
    match g {
        Gesture::Type(_) => Gesture::Type(None),
        Gesture::Launch(_) => Gesture::Launch(String::new()),
        Gesture::OpenUrl(_) => Gesture::OpenUrl(String::new()),
        Gesture::Unknown(_) => Gesture::Unknown(UNNAMED.to_owned()),
        // Points, times and the keys of a fixed list.
        Gesture::Tap(_)
        | Gesture::LongPress { .. }
        | Gesture::Swipe { .. }
        | Gesture::Key(_)
        | Gesture::Wait(_) => g.clone(),
    }
}

/// The caption of a step without what it was done to; `said` is the full one.
fn caption(g: &Gesture, said: &str) -> String {
    match g {
        Gesture::Tap(_) => pointer_caption("Tap", None),
        Gesture::LongPress { .. } => pointer_caption("Press and hold", None),
        Gesture::Type(_) => type_caption(None, None),
        Gesture::Launch(_) => "Open an app".to_owned(),
        Gesture::OpenUrl(_) => link_caption(None),
        // "Swipe up", "Press Return", "Wait 2 s": they name nothing on the screen.
        Gesture::Swipe { .. } | Gesture::Key(_) | Gesture::Wait(_) => said.to_owned(),
        Gesture::Unknown(_) => "An action".to_owned(),
    }
}

fn state(s: &StepState) -> StepState {
    match s {
        StepState::Unknown(_) => StepState::Unknown(UNNAMED.to_owned()),
        // The reason of a failure is one of a fixed list.
        StepState::Running | StepState::Done | StepState::Failed(_) | StepState::Stopped => {
            s.clone()
        }
    }
}
