//! UniFFI bridge exposing the Jarvis core session, memory and proto types to the Swift
//! shell.
//!
//! Swift-visible surface (UniFFI namespace `jarvis_core`, Swift module `JarvisCore`):
//!
//! - `JarvisSession(config:task:memoryJson:) throws`, `step(nowMs:event:) -> Effect`,
//!   `progress() throws -> SessionProgress`, `finish() throws -> String`,
//!   `lastObservationIssue() throws -> String?` ([`JarvisSession`]).
//! - `JarvisSkills(json:) throws`: the skill store and matcher (`list`, `get`, `upsert`,
//!   `remove`, `setKind`, `recordRun`, `matchTask`, `context`, `contextForMatch`,
//!   `taskText`, `promoteFlow`, `toJson`, `loadIssues`, `hasLoadIssues`) ([`JarvisSkills`]). A session runs a skill
//!   through `SessionConfig.skill`.
//! - `JarvisWorkflows(json:) throws`: the workflow store (`list`, `get`, `upsert`,
//!   `remove`, `setEnabled`, `warnings`, `matchPhrase`, `forExternal`, `due`,
//!   `nextScheduled`, `recordRun`, `toJson`, `loadIssues`, `hasLoadIssues`, `damagedIds`)
//!   and `JarvisWorkflowRun(workflow:limits:)` (`step(nowMs:event:skills:)`, `finish`,
//!   `awaiting`, `pending`, `outcome`, ...) ([`JarvisWorkflows`], [`JarvisWorkflowRun`]);
//!   `resolveUtterance(skills:workflows:text:)`, `defaultRunLimits()`,
//!   `weekdayFromIndex(index:)` and the `schedule*` functions.
//! - `JarvisRemoteHub(storeJson:phoneName:) throws` (the phone's remote-control hub) and
//!   `JarvisRemoteClient.pair/connect` (a remote device), plus `neverRemoteApprove()`,
//!   `remotelyApprovable(category:)`, `newDeviceRemotePermissions()`
//!   ([`JarvisRemoteHub`], [`JarvisRemoteClient`]; secrets and shell duties in `remote.rs`).
//! - `JarvisViewer(config:) throws` (the Live view of one run) and
//!   `JarvisViewer.decoded(bytes:config:) throws` (a timeline received as bytes):
//!   `feed(update:)` once per driver update (`CoreViewerUpdate` mirrors `DriverUpdate`),
//!   `scene(query:)` once per drawn frame (a flat `CoreSceneQuery` in, a flat
//!   `CoreLiveScene` out), `timeline()` (steps and screen summaries, no wireframes),
//!   `screen(id:)` (one wireframe), `encode()` (the versioned wire bytes for the remote
//!   stream), `replay(action:nowMs:reduceMotion:)`, `replayStatus()`, `generation()`;
//!   `viewerWireVersion()` ([`JarvisViewer`]; the logic is the `jarvis-viewer` crate,
//!   records carry a `Core` prefix so they never collide with the shell's `Viewer*` types).
//! - `JarvisRunnerClientChannel(key:entropy:)` (the app) and
//!   `JarvisRunnerServerChannel(key:entropy:)` (Jarvis's own runner process): the
//!   authenticated loopback runner protocol (`start`, `receive`, `request`, `reply`,
//!   `isOpen`), plus `runnerProtocolVersion()` ([`JarvisRunnerClientChannel`]; the logic is
//!   the `jarvis-runner` crate, shell duties in `runner_channel.rs`).
//! - `JarvisVoice(settings:)`: the voice state machine (`step(nowMs:event:) throws ->
//!   [VoiceEffect]`, `status()`, `settings()`), plus `voiceTimings()` and
//!   `defaultVoiceSettings()` ([`JarvisVoice`]; the logic is the `jarvis-voice` crate,
//!   records carry a `Voice` prefix).
//! - `LocalModel.open(path:options:) throws`: a language model running inside the app
//!   (`info`, `warmUp(system:)`, `generate(request:)`, `cancel`, `progress`; `setInFront` and
//!   `setCpuLimits` for iOS's limit on processor time in the background), plus
//!   `localModelsBuiltIn()`, `localModelMemory(path:options:)`, `localModelStrictLimit()` and
//!   its own error enum `LocalModelError` ([`LocalModel`]; the logic is the `jarvis-llm`
//!   crate).
//! - `JarvisWake()`: the wake phrase in the microphone's sound (`feed(pcm:) throws ->
//!   [WakeDetection]`, `reset()`, `work()`) ([`JarvisWake`];
//!   the engine is the `jarvis-wake` crate).
//! - The owner's backup file: `backupSummary(stores:)`, `makeBackup(…)`,
//!   `backupNeedsPassphrase(file:)` and `JarvisBackup.open(file:passphrase:)` (`info`,
//!   `plan(stores:nowMs:)`, `merge(stores:take:nowMs:)`), with its own error enum
//!   `BackupFileError` ([`JarvisBackup`]; the logic is the `jarvis-backup` crate, shell duties
//!   in `backup.rs`).
//! - The owner's list of learned routines: `learnedRoutines(memoryJson:appNames:)`,
//!   `memoryWithoutRoutines(memoryJson:ids:)` and `cleanedMemory(memoryJson:)` ([`RoutineInfo`];
//!   the shell saves the text they return).
//! - Free functions: `actionJsonSchema()`, `actionGbnf()`, `systemPrompt()`,
//!   `coreVersion()`, `parseRunnerTextToScreen(snapshot:)`, `defaultPolicy()`,
//!   `defaultModelProfile()`, `defaultSessionConfig()`, `shownAppName(name:bundleId:)` (an
//!   app's name inside a line the shell writes, as the core's questions show it), and for
//!   the Live view
//!   `redactScreenText(text:)` and `fieldValueIsHidden(role:label:placeholder:identifier:secure:)`
//!   ([`api`]; kept for the shell's Swift Live view until it uses `JarvisViewer`).
//! - Mirrors of every type in the `Event`/`Effect` graph as records and enums
//!   ([`types`]), converted to and from `jarvis-proto` in `convert.rs` (`From`/`TryFrom`).
//! - One error enum, [`JarvisError`], for everything but `LocalModel` and the backup file.
//!
//! Panic containment is described in `guard.rs`; the parse-failure behaviour of the
//! runner-text event in `runner.rs`.
//!
//! `unsafe_code` is forbidden here like in every other crate: the UniFFI 0.32 macro
//! expansions do contain `unsafe`, but rustc does not apply the lint to code spanned by an
//! external proc macro, so no allowance is needed (checked; see `Cargo.toml`).

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

uniffi::setup_scaffolding!("jarvis_core");

pub mod api;
mod backup;
mod convert;
mod error;
mod guard;
mod history;
mod live_remote;
mod llm;
mod remote;
mod routines;
mod runner;
mod runner_channel;
mod session;
mod skills;
pub mod types;
mod viewer;
mod voice;
mod wake;
mod workflows;

pub use backup::{
    backup_app_levels, backup_max_file_bytes, backup_min_passphrase_chars, backup_needs_passphrase,
    backup_passphrase_problem, backup_summary, make_backup, BackupAppLevel, BackupFate,
    BackupFileError, BackupInfo, BackupLeftOut, BackupMerged, BackupPartKind,
    BackupPassphraseProblem, BackupPlan, BackupRefused, BackupRoutineLine, BackupSkillLine,
    BackupStores, BackupSummary, BackupTake, BackupWorkflowLine, JarvisBackup,
};
pub use error::JarvisError;
pub use history::{
    kept_task, memory_without_approvals, memory_without_tasks, KeptTask, StandingApprovals,
};
pub use live_remote::{CoreDeltaApplied, CoreResyncReason, CoreViewerFed};
pub use llm::{
    local_model_memory, local_model_strict_limit, local_models_built_in, LocalCpuLimit,
    LocalCpuScope, LocalModel, LocalModelBeat, LocalModelError, LocalModelInfo, LocalModelMemory,
    LocalModelOptions, LocalModelTemplate, LocalPhase, LocalProgress, LocalReply, LocalRequest,
    LocalStop, PrefixReuse,
};
pub use remote::{
    never_remote_approve, new_device_remote_permissions, remote_heartbeat, remote_min_entropy_len,
    remote_phone_recognised, remote_protocol_version, remote_scanned_code, remote_task_problem,
    remotely_approvable, JarvisRemoteClient, JarvisRemoteHub,
};
pub use routines::{
    cleaned_memory, learned_routines, memory_without_routines, routines_of_skill, RoutineInfo,
};
pub use runner_channel::{
    runner_protocol_version, JarvisRunnerClientChannel, JarvisRunnerServerChannel,
    RunnerChannelProblem, RunnerClientEvent, RunnerOutgoingRequest, RunnerServerEvent,
    RunnerWireLockState, RunnerWireReply, RunnerWireRequest, RunnerWireScreenshot,
    RunnerWireSnapshot,
};
pub use session::JarvisSession;
pub use skills::{built_in_skills, learned_flows, skill_values_problem, JarvisSkills};
pub use types::*;
pub use viewer::{
    viewer_wire_version, CoreApprovalMark, CoreApprovalTarget, CoreCursorPhase, CoreLiveScene,
    CoreReplayAction, CoreReplaySpeed, CoreReplayStatus, CoreSceneQuery, CoreSceneTone,
    CoreViewerActivity, CoreViewerChange, CoreViewerConfig, CoreViewerElement,
    CoreViewerElementKind, CoreViewerFrameKey, CoreViewerGesture, CoreViewerOutcome,
    CoreViewerScreen, CoreViewerScreenInfo, CoreViewerSource, CoreViewerStep, CoreViewerStepState,
    CoreViewerTimeline, CoreViewerUpdate, JarvisViewer,
};
pub use voice::{
    default_voice_settings, voice_origin_to_proto, voice_timings, JarvisVoice, VoiceCue,
    VoiceEffect, VoiceEvent, VoicePhase, VoiceScene, VoiceSettings, VoiceSpeakAnswers, VoiceStatus,
    VoiceTaskEvent, VoiceTaskOrigin, VoiceTimings, VoiceUtteranceKind,
};
pub use wake::{JarvisWake, WakeDetection, WakeWork};
pub use workflows::{
    default_run_limits, resolve_utterance, schedule_is_due, schedule_minutes_since_last,
    schedule_minutes_until_next, weekday_from_index, workflow_templates, JarvisWorkflowRun,
    JarvisWorkflows,
};

/// Converts an FFI event the way `step` does, for tests and tools (the second value is the
/// runner-text parse note, if any).
pub fn event_to_proto(event: Event) -> (jarvis_proto::Event, Option<String>) {
    convert::event_into_proto(event)
}
