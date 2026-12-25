//! The phone's side: [`RemoteHub`], a sans-IO state machine.
//!
//! The shell feeds it what happens (a connection opened, bytes arrived, the agent made
//! progress, the owner revoked a device) and carries out the [`HubEffect`]s it returns,
//! **in order** (in particular, persist on [`HubEffect::StoreChanged`] before sending the
//! bytes that follow it). The hub never reads a clock or a random source: `now_ms`
//! (monotonic milliseconds) and `entropy` (at least 32 bytes from the OS CSPRNG, e.g.
//! `SecRandomCopyBytes`, fresh for every call) arrive as arguments.
//!
//! # Clock
//!
//! Every check uses the hub's own monotonic clock, never the raw `now_ms`. It starts at
//! the first `now_ms`, advances by every forward step of `now_ms`, and ignores a backward
//! step (re-anchoring on the new value). So it never runs backwards (and is never below
//! a time already seen), and a shell clock that steps back does not stop time either: a
//! pairing offer, a handshake, an idle connection, a lockout and a rate window all keep
//! counting real elapsed time. All timestamps the hub reports (`expires_at_ms`,
//! `at_ms`, lockout ends) are on this clock; they equal the shell's until its clock steps
//! back.
//!
//! # Entropy misuse
//!
//! The shell is still responsible for fresh CSPRNG entropy, but mistakes are contained:
//! obviously non-random entropy is refused ([`crate::crypto::check_entropy`]); the
//! pairing secret, the phone nonce and the phone's ephemeral key are derived from it with
//! HKDF under separate labels, so nothing on the wire reveals the secret; a persisted
//! counter and the clock are mixed into every phone nonce, so repeated entropy never
//! repeats a nonce or an ephemeral key; and a recently seen `(device id, remote nonce)`
//! is refused, so a recorded `ConnectRequest` cannot be replayed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use jarvis_proto::{ConfirmRequest, Outcome, OutcomeStatus, Progress, RiskCategory};
use jarvis_safety::contains_secret;
use jarvis_viewer::delta::DeltaClass;
use jarvis_viewer::{DeltaEncoder, ViewerTimeline};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::codec::PROTOCOL_VERSION;
use crate::codec::{encode_record, DeviceId, Kind, Record, RecordError, RecordReader};
use crate::crypto::{
    auth_key, check_entropy, confirm_check, confirm_commitment, connect_phone_mac,
    derive_device_id, derive_device_key, pair_key, pair_phone_mac, pairing_secret_from_entropy,
    pick_index, verify_connect_client_mac, verify_pair_client_mac, Channel, Ephemeral,
    PairingSecret, Secret32, Side, Transcript, CONFIRM_LEN, MAC_LEN, NONCE_LEN, PUBLIC_LEN,
};
use crate::error::{HubError, MessageError, PersistError};
use crate::message::{CatalogEntry, ClientMessage, DenyReason, ErrorCode, ServerMessage};
use crate::pairing::{format_code, qr_payload, PairingOffer, PAIRING_TTL_MS};
use crate::permissions::{remotely_approvable, RemotePermissions};
use crate::store::{
    clean_name, DeviceInfo, DeviceRecord, DeviceStore, PendingRecord, StoredHub, MAX_DEVICES,
    MAX_DEVICE_NAME_BYTES, MAX_LEASE,
};
use crate::text::{clean_text, redact_text};
use crate::viewer::{
    ViewerEndReason, ViewerMessage, ViewerRequest, MIN_SCREEN_INTERVAL_MS, VIEWER_QUEUE_BYTES,
    VIEWER_WINDOW_BYTES,
};

/// The shell's identifier for one transport connection.
pub type ConnId = u64;

/// Most simultaneous authenticated connections (all devices together). A table of this
/// many refuses a new connection at once (`TooManyConnections`); one of them is never
/// evicted by another device (a device may replace only its own, see
/// [`MAX_CONNECTIONS_PER_DEVICE`]).
pub const MAX_CONNECTIONS: usize = 8;
/// Most connections still in their handshake, kept apart from [`MAX_CONNECTIONS`] (second
/// break-it review F1: with one shared table of 8, a LAN host opening more than 8
/// connections per round trip evicted the owner's handshake every time). When they are
/// full, a new connection takes the place of one picked at random from shell entropy (so a
/// flood cannot aim at the owner's); an authenticated connection is never evicted for one.
pub const MAX_HANDSHAKES: usize = 32;
/// Most authenticated connections of one confirmed device: room for a reconnect while the
/// old connection has not timed out yet. A new connection of a device at its cap replaces
/// that device's own oldest one (never another device's).
pub const MAX_CONNECTIONS_PER_DEVICE: usize = 2;
/// Most authenticated connections of a device waiting for the owner's confirmation (second
/// break-it review F2: one paired with a glimpsed code held every slot with pings).
pub const MAX_CONNECTIONS_PER_PENDING_DEVICE: usize = 1;
/// A connection must finish its handshake this soon after opening, in milliseconds.
pub const HANDSHAKE_TIMEOUT_MS: u64 = 10_000;
/// A connected device sends a ping when this long has passed since the last one.
pub const PING_INTERVAL_MS: u64 = 15_000;
/// Pings a device sends without hearing anything from the phone. When the next one is due
/// it takes the connection for lost instead: after 45 seconds of silence at the latest.
pub const MAX_UNANSWERED_PINGS: u32 = 2;
/// How long a device waits for the phone's answer to a command (a stop, a typed task, an
/// answer to a question) while it hears nothing at all, before it takes the connection for
/// lost and says that the command was not confirmed. Longer than a full Live view window
/// (128 KiB and a snapshot) takes on a slow Wi-Fi of 1 Mbit/s, which is ahead of the answer.
pub const ANSWER_TIMEOUT_MS: u64 = 10_000;
/// An authenticated connection that sends nothing for this long is closed (devices ping).
/// It is applied before the bytes that arrived meanwhile are read, so a command that waited
/// in the network while Jarvis was suspended for longer than this is never carried out.
/// Before the review of 2026-12-24 it was 120 s, for devices that pinged every 30 s; those
/// still fit.
pub const IDLE_TIMEOUT_MS: u64 = 60_000;
// The phone never gives up on a device that still pings, not even with one ping late.
const _: () = assert!(IDLE_TIMEOUT_MS >= 3 * PING_INTERVAL_MS);
/// Length of a rate-limit window, in milliseconds.
pub const RATE_WINDOW_MS: u64 = 1_000;
/// Messages accepted per connection per window; the rest are dropped (except `Cancel`).
pub const RATE_MAX_MESSAGES: u32 = 20;
/// Failed MAC checks (per device for connects, per offer for pairing) before a lockout.
/// A connect lockout only changes how forged requests are refused: a request that carries
/// a valid proof for the device is accepted whatever its lockout (break-it review F1: the
/// device id travels in clear, so anyone on the network could otherwise keep it out).
pub const LOCKOUT_THRESHOLD: u32 = 5;
/// First lockout, in milliseconds; doubles with every further failure.
pub const LOCKOUT_BASE_MS: u64 = 5_000;
/// Longest connect lockout, in milliseconds.
pub const LOCKOUT_MAX_MS: u64 = 10 * 60_000;
/// Longest single pairing lockout, in milliseconds.
pub const PAIR_LOCKOUT_MAX_MS: u64 = 30_000;
/// Most time one pairing offer spends locked, in milliseconds (a fifth of its lifetime).
/// Once it is used up, wrong codes for that offer are still counted and shown on the
/// phone but no longer lock it: a network host without the code cannot keep the owner
/// from pairing for more than this. Guessing stays hopeless (see the crate docs).
pub const PAIR_LOCKOUT_BUDGET_MS: u64 = 60_000;
/// A device paired but not confirmed on the phone within this long is removed.
pub const PENDING_CONFIRM_TTL_MS: u64 = 10 * 60_000;
/// Confirmation request ids are leased in blocks of this size (one persist per block), so
/// a restarted hub never reuses an id an old question card may still carry.
pub const REQUEST_LEASE_BLOCK: u64 = 64;
/// A failure counter with no new failure for this long starts again from zero.
pub const FAILURE_MEMORY_MS: u64 = 15 * 60_000;
/// Pre-authentication audit entries are merged per window of this length: the first
/// event in a window is logged in full, the rest are counted in one summary entry.
pub const PREAUTH_AUDIT_WINDOW_MS: u64 = 60_000;
/// The same for what an authenticated device does, for each device and kind of entry: a
/// device that repeats itself cannot fill the owner's log. What a device started or decided,
/// and what the owner decided about it, is always logged in full.
pub const DEVICE_AUDIT_WINDOW_MS: u64 = 60_000;
/// `(device id, remote nonce)` pairs remembered to refuse replayed connect requests.
pub const RECENT_CONNECTS: usize = 1_024;
/// The phone-nonce counter is leased in blocks of this size (one persist per block).
pub const NONCE_LEASE_BLOCK: u64 = 64;
/// Longest accepted task text, in characters.
pub const MAX_TASK_TEXT_CHARS: usize = 2_000;
/// Why the phone would refuse a typed task before it even looks at permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskTextProblem {
    /// Nothing is left of it once cleaned.
    Empty,
    /// More than [`MAX_TASK_TEXT_CHARS`] characters once cleaned.
    TooLong {
        /// How many it has.
        chars: usize,
    },
}

/// The text of a task as the hub would start it: controls and invisible characters removed,
/// whitespace runs made one space. A device asks the same question before it sends the
/// text, so that what the phone would refuse stays in the owner's hands.
pub fn task_text(text: &str) -> Result<String, TaskTextProblem> {
    let text = clean_text(text, usize::MAX, false);
    match text.chars().count() {
        0 => Err(TaskTextProblem::Empty),
        chars if chars > MAX_TASK_TEXT_CHARS => Err(TaskTextProblem::TooLong { chars }),
        _ => Ok(text),
    }
}

/// Longest accepted skill or workflow id, in characters.
pub const MAX_ID_CHARS: usize = 128;
/// Most skill arguments.
pub const MAX_SKILL_ARGS: usize = 16;
/// Longest skill argument name, in characters.
pub const MAX_SKILL_ARG_KEY_CHARS: usize = 64;
/// Longest skill argument value, in characters (longer values are cut).
pub const MAX_SKILL_ARG_VALUE_CHARS: usize = 2_000;
/// Most characters across all skill argument values.
pub const MAX_SKILL_ARGS_TOTAL_CHARS: usize = 4_000;
/// Longest screen text forwarded in one progress event, in characters.
pub const MAX_SCREEN_TEXT_CHARS: usize = 4_000;
/// Longest forwarded question or step, in characters.
pub const MAX_SUMMARY_CHARS: usize = 500;
/// Longest forwarded answer of a task, in characters: as long as a session's own
/// (`jarvis_agent`), so a device shows what the phone shows.
pub const MAX_ANSWER_CHARS: usize = 2_000;
/// Most catalog entries kept per list.
pub const MAX_CATALOG_ENTRIES: usize = 64;
/// Longest description in the catalog (of an entry, or of a value it asks for), in characters.
pub const MAX_CATALOG_TEXT_CHARS: usize = 200;

/// Why the hub closed a connection. For the shell and the audit log only: the remote is
/// told nothing, it just sees the connection close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    /// A handshake or frame failed authentication, or arrived out of order. Opaque on
    /// purpose: wrong code, expired code, unknown device, bad MAC, bit flips and garbage
    /// all look the same.
    AuthFailed,
    /// A connect request repeated a recently seen `(device id, remote nonce)`.
    Replayed,
    /// Handshakes for this device (or pairing) are locked out after repeated failures.
    /// For a device, only a request that fails its MAC check is refused this way.
    LockedOut,
    /// The handshake did not finish within [`HANDSHAKE_TIMEOUT_MS`].
    HandshakeTimeout,
    /// Nothing received for [`IDLE_TIMEOUT_MS`].
    IdleTimeout,
    /// [`MAX_CONNECTIONS`] already authenticated, or this handshake gave its place to a
    /// newer one ([`MAX_HANDSHAKES`]), or a newer connection of the same device replaced
    /// this one ([`MAX_CONNECTIONS_PER_DEVICE`]).
    TooManyConnections,
    /// The shell reused a connection id that is still open.
    DuplicateConnection,
    /// A record was larger than allowed or the buffer limit was hit.
    TooLarge,
    /// The device was revoked.
    Revoked,
    /// Pairing succeeded cryptographically but [`MAX_DEVICES`] are already paired.
    TooManyDevices,
    /// The shell passed entropy that is obviously not random.
    BadEntropy,
    /// The peer closed the connection.
    PeerClosed,
    /// An internal error (key schedule or counter exhaustion), or the shell could not
    /// write the store ([`RemoteHub::store_write_failed`]).
    Internal,
}

/// One entry of the phone's remote-control audit log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// The hub's monotonic clock (see the module docs).
    pub at_ms: u64,
    /// Connection, when one is involved.
    pub conn_id: Option<ConnId>,
    /// Authenticated (or claimed) device, when known.
    pub device_id: Option<DeviceId>,
    /// What happened.
    pub event: AuditEvent,
    /// 0: this happened once, now. Otherwise the entry stands for what the device repeated in
    /// the minute ([`DEVICE_AUDIT_WINDOW_MS`]) after an entry of this kind: so many more, one
    /// after the other, without their details.
    #[serde(default)]
    pub more: u32,
}

/// What an [`AuditEntry`] records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuditEvent {
    /// The pairing offer expired unused.
    PairingExpired,
    /// A device was paired (it proved it holds the key on its first frame). It holds no
    /// permission until the owner confirms it on the phone ([`AuditEvent::DeviceConfirmed`]).
    Paired {
        /// Its name.
        name: String,
    },
    /// The owner confirmed a paired device on the phone: it now has the new-device
    /// permissions.
    DeviceConfirmed,
    /// A paired device was not confirmed in time and was removed.
    PendingExpired,
    /// Pairing completed cryptographically but the connection closed before the remote
    /// confirmed it; the device was not added.
    PairingAbandoned,
    /// A device authenticated on a connection.
    Connected,
    /// A connection was closed by the hub or the peer.
    Closed {
        /// Why.
        reason: CloseReason,
    },
    /// A connection was refused before any handshake work.
    ConnectionRefused {
        /// Why.
        reason: CloseReason,
    },
    /// A pairing or connect MAC check failed.
    HandshakeFailed {
        /// Failures counted so far (for this device, or for pairing).
        failures: u32,
    },
    /// Further pre-authentication events in the last window, merged into one entry.
    PreAuthSuppressed {
        /// How many were not logged individually.
        count: u32,
        /// Start of the window.
        since_ms: u64,
    },
    /// Handshakes (for `device_id`, or pairing when it is absent) are locked out.
    LockedOut {
        /// End of the lockout (shell clock).
        until_ms: u64,
    },
    /// A request was carried out.
    Accepted {
        /// The message type.
        request: String,
        /// Redacted detail (task text, skill id, decision).
        detail: Option<String>,
    },
    /// A request was refused by policy.
    Denied {
        /// The message type.
        request: String,
        /// Why.
        reason: DenyReason,
    },
    /// An authenticated message could not be served.
    Rejected {
        /// The message type (cleaned), when it could be read.
        request: Option<String>,
        /// Why.
        code: ErrorCode,
    },
    /// The owner revoked a device.
    Revoked,
    /// The owner changed a device's permissions.
    PermissionsChanged {
        /// The new permissions.
        permissions: RemotePermissions,
    },
}

/// The part of the owner's log an entry belongs to. Each part has room there that the others
/// never use up, so that no device can push out what the owner may want to look up later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditShare {
    /// What a device decided (the answer to a question), and what was decided about a device:
    /// paired, confirmed, its permissions, removed.
    Decided,
    /// What a device started. A part of its own: a device can start and stop as often as it
    /// likes.
    Started,
    /// The rest: who connected, what was refused, who looked on.
    Rest,
}

impl AuditEvent {
    /// The part of the log it belongs to.
    pub fn share(&self) -> AuditShare {
        match self {
            AuditEvent::Paired { .. }
            | AuditEvent::DeviceConfirmed
            | AuditEvent::PendingExpired
            | AuditEvent::Revoked
            | AuditEvent::PermissionsChanged { .. } => AuditShare::Decided,
            AuditEvent::Accepted { request, .. } => match request.as_str() {
                "decision" | WATCH_SCREEN_PERMISSION => AuditShare::Decided,
                "start_task" | "run_skill" | "run_workflow" => AuditShare::Started,
                _ => AuditShare::Rest,
            },
            _ => AuditShare::Rest,
        }
    }

    /// The entry without what may differ from one time to the next, when a device can bring it
    /// about as often as it likes: two with the same rest are of one kind. What was started or
    /// decided is none: every one of those is logged in full. There are only so many kinds: a
    /// name the device chose itself (of a message nobody knows) is left out.
    fn repeatable(&self) -> Option<AuditEvent> {
        if self.share() != AuditShare::Rest {
            return None;
        }
        match self {
            AuditEvent::Connected | AuditEvent::Closed { .. } | AuditEvent::Denied { .. } => {
                Some(self.clone())
            }
            AuditEvent::Accepted { request, .. } => Some(AuditEvent::Accepted {
                request: request.clone(),
                detail: None,
            }),
            AuditEvent::Rejected { request, code } => Some(AuditEvent::Rejected {
                request: (request.clone()).filter(|_| *code != ErrorCode::UnknownMessage),
                code: *code,
            }),
            _ => None,
        }
    }
}

/// The name the change of the `watch_screen` permission has in the log.
const WATCH_SCREEN_PERMISSION: &str = "watch_screen_permission";

/// What the shell must do. Carry them out in order.
#[derive(Debug, Clone, PartialEq)]
pub enum HubEffect {
    /// Write `bytes` to the connection.
    Send {
        /// Connection.
        conn_id: ConnId,
        /// Bytes to write.
        bytes: Vec<u8>,
    },
    /// Close the connection. The hub has already forgotten it.
    Close {
        /// Connection.
        conn_id: ConnId,
        /// Why (for logs; nothing is sent to the remote).
        reason: CloseReason,
    },
    /// Persist [`RemoteHub::to_json`] to the Keychain now, before carrying out the
    /// effects that follow (they may depend on it: a new device, a nonce lease).
    StoreChanged,
    /// Start a free-text task on behalf of a device. Report back with
    /// [`LocalEvent::SessionStarted`] / [`LocalEvent::SessionFinished`] carrying
    /// `task_id` (`SessionFinished` alone if it cannot start).
    StartTask {
        /// Hub-issued id for this request.
        task_id: u64,
        /// Requesting device.
        device_id: DeviceId,
        /// Cleaned task text.
        text: String,
    },
    /// Run a listed skill on behalf of a device. Report back as for `StartTask`.
    RunSkill {
        /// Hub-issued id for this request.
        task_id: u64,
        /// Requesting device.
        device_id: DeviceId,
        /// Skill id (present in the catalog).
        id: String,
        /// Cleaned, capped arguments.
        args: BTreeMap<String, String>,
    },
    /// Run a listed workflow on behalf of a device. Report back as for `StartTask`.
    RunWorkflow {
        /// Hub-issued id for this request.
        task_id: u64,
        /// Requesting device.
        device_id: DeviceId,
        /// Workflow id (present in the catalog).
        id: String,
    },
    /// Cancel one task: a remote asked, or the device that requested it was revoked.
    /// Cancel only if `task_id` names what is running (`None`: the task the owner
    /// started on the phone, which only an explicit remote `Cancel` can name).
    CancelTask {
        /// Requesting (or revoked) device.
        device_id: DeviceId,
        /// The task to cancel.
        task_id: Option<u64>,
    },
    /// Answer the pending confirmation. Feed the session `UserDecision { approved }` only
    /// if `request_id` is still the confirmation on screen and `category` matches it.
    Decide {
        /// Hub request id (see [`RemoteHub::pending_request_id`]).
        request_id: u64,
        /// The answer.
        approved: bool,
        /// The category the hub checked, to re-check against the prompt on screen.
        category: RiskCategory,
        /// Deciding device, for the task log.
        device_id: DeviceId,
    },
    /// A device was paired (followed by [`HubEffect::StoreChanged`]). It is pending: it
    /// holds no permission and is listed by [`RemoteHub::pending_devices`] with its check
    /// string until the owner confirms it ([`RemoteHub::confirm_device`]) or removes it.
    DevicePaired {
        /// The new device.
        device: DeviceInfo,
    },
    /// The owner confirmed a pending device (followed by [`HubEffect::StoreChanged`]).
    DeviceConfirmed {
        /// The device, with its permissions now.
        device: DeviceInfo,
    },
    /// Append to the audit log.
    Audit {
        /// The entry.
        entry: AuditEntry,
    },
}

/// What happened on the phone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LocalEvent {
    /// A session started. `task_id` is the id from the `StartTask`/`RunSkill`/
    /// `RunWorkflow` effect it carries out, or `None` for a task the owner started on the
    /// phone (no remote origin; revoking a device never cancels it).
    SessionStarted {
        /// Hub task id, or `None` for a local task.
        task_id: Option<u64>,
        /// The device the task belongs to, as the shell knows it (`None` for a local task).
        /// Needed when the task was started through an earlier hub (remote control was
        /// switched off and on during it, or the hub was rebuilt): this hub never issued
        /// `task_id`, and without the device it would neither tell it how its task ends nor
        /// stop the task when the owner removes it. Ignored for a device that is not paired.
        #[serde(default)]
        device_id: Option<DeviceId>,
    },
    /// The session made progress.
    Progress {
        /// The session's progress snapshot.
        progress: Progress,
        /// Screen text for remotes with `see_screen_text`. Build it from
        /// `jarvis_safety::redact_screen` output (secure fields already empty); the hub
        /// redacts it again before sending. Dropped when `progress.screen_locked` or
        /// `progress.waiting_for_unlock` is set (sixteenth review, F9: no lock-screen
        /// content reaches a remote device).
        screen_text: Option<String>,
    },
    /// The session asks for a confirmation. The hub assigns it an id; read it with
    /// [`RemoteHub::pending_request_id`] and pass it back in `ConfirmResolved`.
    ConfirmRequested {
        /// The request.
        request: ConfirmRequest,
    },
    /// A confirmation was answered (on the phone or after a `Decide`). Ignored unless
    /// `request_id` is the one pending, so a late answer cannot clear a newer prompt.
    ConfirmResolved {
        /// The hub request id it answers.
        request_id: u64,
        /// The answer.
        approved: bool,
    },
    /// A session ended, or a requested start failed. Ignored unless `task_id` matches
    /// the running task or the requested one.
    SessionFinished {
        /// Hub task id, or `None` for a local task.
        task_id: Option<u64>,
        /// How it ended.
        outcome: Outcome,
    },
    /// The owner revoked a device: its key is forgotten and its connections close now.
    DeviceRevoked {
        /// The device.
        device_id: DeviceId,
    },
    /// The owner changed a device's permissions.
    PermissionsChanged {
        /// The device.
        device_id: DeviceId,
        /// The new permissions.
        permissions: RemotePermissions,
    },
    /// The skills and workflows remotes may list and run.
    CatalogChanged {
        /// Skills.
        skills: Vec<CatalogEntry>,
        /// Workflows.
        workflows: Vec<CatalogEntry>,
    },
}

#[derive(Debug)]
struct Offer {
    secret: PairingSecret,
    expires_at_ms: u64,
    /// Wrong codes are counted per offer: a new offer starts clean.
    lockout: Lockout,
    /// Time this offer has spent locked (at most [`PAIR_LOCKOUT_BUDGET_MS`]).
    locked_ms: u64,
    /// Wrong codes tried against this offer (shown on the phone).
    wrong_codes: u32,
}

/// A device paired on a connection, kept once its first authenticated frame arrives.
#[derive(Debug)]
struct Provisional {
    record: DeviceRecord,
    check: String,
}

/// A device waiting for the owner's confirmation on the phone.
#[derive(Debug)]
struct PendingDevice {
    record: DeviceRecord,
    check: String,
    /// Removed at this time; `None` until the first call after a restore, then
    /// [`PENDING_CONFIRM_TTL_MS`] after its pairing time (or after that call, if the clock
    /// is then earlier than the pairing time).
    expires_at_ms: Option<u64>,
}

impl PendingDevice {
    /// When it is removed unless the owner confirms it.
    fn deadline(&self, now: u64) -> u64 {
        // Break-it review F3: a restored device keeps the 10 minutes it was given at
        // pairing (the shell's clock is the wall clock), so relaunching Jarvis does not
        // extend them. Only a clock that went back before the pairing time (it cannot be
        // trusted then) starts them again from now.
        self.expires_at_ms.unwrap_or_else(|| {
            let paired = self.record.paired_at_ms;
            let from = if now >= paired { paired } else { now };
            from.saturating_add(PENDING_CONFIRM_TTL_MS)
        })
    }
}

/// A device waiting for confirmation, for the phone's Remote control screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDeviceInfo {
    /// The device (its permissions are all off).
    pub device: DeviceInfo,
    /// The check string the device showed after pairing ("123 456").
    pub check: String,
    /// When it is removed unless confirmed (hub clock).
    pub expires_at_ms: Option<u64>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Lockout {
    failures: u32,
    last_failure_ms: u64,
    locked_until_ms: u64,
}

impl Lockout {
    fn locked(&self, now: u64) -> bool {
        now < self.locked_until_ms
    }

    /// Counts one failed MAC check; returns the new lockout end if one was armed.
    fn fail(&mut self, now: u64) -> Option<u64> {
        self.fail_capped(now, LOCKOUT_MAX_MS)
    }

    /// [`Lockout::fail`] with a longest lockout of `max_ms`.
    fn fail_capped(&mut self, now: u64, max_ms: u64) -> Option<u64> {
        if self.failures > 0 && now.saturating_sub(self.last_failure_ms) >= FAILURE_MEMORY_MS {
            self.failures = 0;
        }
        self.failures = self.failures.saturating_add(1);
        self.last_failure_ms = now;
        if self.failures < LOCKOUT_THRESHOLD {
            return None;
        }
        let shift = (self.failures - LOCKOUT_THRESHOLD).min(16);
        let ms = LOCKOUT_BASE_MS.saturating_mul(1u64 << shift).min(max_ms);
        self.locked_until_ms = now.saturating_add(ms);
        Some(self.locked_until_ms)
    }
}

#[derive(Debug)]
enum Phase {
    Handshake {
        /// Taken (and dropped, zeroizing it) by the first handshake record.
        eph: Option<Box<Ephemeral>>,
    },
    Established {
        channel: Box<Channel>,
        device_id: DeviceId,
        /// A device paired on this connection, not yet confirmed by a data frame.
        provisional: Option<Box<Provisional>>,
        subscribed: bool,
        window_start_ms: u64,
        window_count: u32,
        /// The Live view stream, while this connection watches.
        watch: Option<Box<Watch>>,
        /// Bytes of `Send` effects the shell has not yet reported written.
        in_flight: usize,
    },
}

/// One connection's Live view stream (see [`crate::viewer`]).
#[derive(Debug, Default)]
struct Watch {
    /// The next thing to send is a snapshot (start, resync, overflow).
    needs_snapshot: bool,
    /// `viewer_delta` plaintexts, sealed when handed out (in order).
    queue: VecDeque<Vec<u8>>,
    queued_bytes: usize,
    /// A screen held back by the rate limit (a newer one replaces it).
    pending_screen: Option<Vec<u8>>,
    last_screen_ms: Option<u64>,
}

impl Watch {
    /// Queues a message; on overflow drops the queue and asks for a snapshot instead.
    fn enqueue(&mut self, msg: Vec<u8>) {
        if self.needs_snapshot {
            return;
        }
        if self.queued_bytes.saturating_add(msg.len()) > VIEWER_QUEUE_BYTES {
            self.resync();
            return;
        }
        self.queued_bytes += msg.len();
        self.queue.push_back(msg);
    }

    /// Offers one delta of the live stream.
    fn offer(&mut self, class: DeltaClass, msg: &[u8], now: u64) {
        if self.needs_snapshot {
            return;
        }
        match class {
            // A held-back screen of the old generation must not follow the new reset.
            DeltaClass::Reset => {
                self.pending_screen = None;
                self.enqueue(msg.to_vec());
            }
            DeltaClass::Side => {
                if self.pending_screen.is_none() && self.screen_due(now) {
                    self.last_screen_ms = Some(now);
                    self.enqueue(msg.to_vec());
                } else {
                    self.pending_screen = Some(msg.to_vec());
                }
            }
            _ => self.enqueue(msg.to_vec()),
        }
    }

    fn screen_due(&self, now: u64) -> bool {
        self.last_screen_ms
            .is_none_or(|l| now.saturating_sub(l) >= MIN_SCREEN_INTERVAL_MS)
    }

    /// Drops what is queued: the next thing sent is a snapshot (coalesced).
    fn resync(&mut self) {
        self.queue.clear();
        self.queued_bytes = 0;
        self.pending_screen = None;
        self.needs_snapshot = true;
    }
}

/// What the pump does next for one watching connection.
enum PumpStep {
    Snapshot,
    Send(Vec<u8>),
    Done,
}

#[derive(Debug)]
struct Conn {
    opened_at_ms: u64,
    last_rx_ms: u64,
    reader: RecordReader,
    phase: Phase,
    /// The last welcome said that a task runs. Whoever was told that is told its end, also
    /// when it has not subscribed yet (it does so once it has read the welcome).
    told_busy: bool,
}

/// How a device's own task ended. The device may have been away: suspended, its connection
/// not yet given up. So the end is kept until the device has said something on the connection
/// it was sent on, a ping interval later or more; on any other connection it is told again.
#[derive(Debug, Clone)]
struct OwnEnd {
    /// The summary redacted, for a device that may see it.
    outcome: Outcome,
    /// What every device is told instead ([`Seen::fixed_end`]).
    fixed: Option<&'static str>,
    /// The connection it was sent on last, and when (`None`: the device had none).
    sent: Option<(ConnId, u64)>,
}

/// What the hub keeps of the running task's progress.
#[derive(Debug, Clone, Copy, Default)]
struct Seen {
    /// The task waited for its owner at the last progress before its end.
    owner_awaited: bool,
    /// The task has ended with words that are the owner's alone (`Progress::private_end`).
    private_end: bool,
}

#[derive(Debug, Clone, Copy)]
struct Requested {
    task_id: u64,
    origin: DeviceId,
}

#[derive(Debug, Clone, Copy)]
struct Running {
    task_id: Option<u64>,
    origin: Option<DeviceId>,
}

#[derive(Debug, Clone)]
struct Pending {
    id: u64,
    category: RiskCategory,
    /// Thirteenth review: the request is `phone_only` (a presumed submit, a link the owner
    /// did not give): no remote may approve it, whatever its category.
    phone_only: bool,
    summary: String,
    decided: bool,
    /// Devices that were sent this `ConfirmPending` (they may decline it).
    notified: BTreeSet<DeviceId>,
    /// Offered to remote devices. `false` when its id may not be durably leased (a store
    /// write failed, see [`RemoteHub::store_write_failed`], or the ids ran out): the phone
    /// still asks its owner, but no device is shown it or may answer it.
    remote: bool,
}

/// Entries of one kind by one device since the last that was logged in full.
#[derive(Debug)]
struct Repeats {
    device_id: DeviceId,
    /// The entry without what differs from one time to the next ([`AuditEvent::repeatable`]).
    kind: AuditEvent,
    since_ms: u64,
    more: u32,
}

#[derive(Debug, Default)]
struct PreAuthAudit {
    started: bool,
    window_start_ms: u64,
    suppressed: u32,
}

/// The phone's remote-control hub. See the crate docs for the protocol and the rules.
#[derive(Debug)]
pub struct RemoteHub {
    phone_name: String,
    devices: Vec<DeviceRecord>,
    /// Paired devices the owner has not confirmed yet (no permission at all).
    pending_devices: Vec<PendingDevice>,
    offer: Option<Offer>,
    conns: BTreeMap<ConnId, Conn>,
    device_lockouts: BTreeMap<DeviceId, Lockout>,
    requested: Option<Requested>,
    running: Option<Running>,
    pending: Option<Pending>,
    /// How the last task of a device ended, until the device has heard it (see
    /// [`OwnEnd`]). In memory only: at most one answer per paired device.
    own_ends: BTreeMap<DeviceId, OwnEnd>,
    /// Seventeenth review: the coarse state last sent to devices without the screen-text
    /// permission (`Some(waiting_for_unlock)`), so they hear only when it changes.
    coarse_sent: Option<bool>,
    /// The running task as its last progress left it, for how its end is told.
    seen: Seen,
    next_request_id: u64,
    /// Request ids below this may have been used before a restart (persisted).
    request_lease: u64,
    next_task_id: u64,
    skills: Vec<CatalogEntry>,
    workflows: Vec<CatalogEntry>,
    /// The hub's monotonic clock (see the module docs).
    last_now_ms: u64,
    /// The raw `now_ms` the clock was last anchored to (`None` before the first call).
    clock_anchor: Option<u64>,
    nonce_counter: u64,
    nonce_lease: u64,
    recent_connects: VecDeque<(DeviceId, [u8; NONCE_LEN])>,
    preauth: PreAuthAudit,
    /// What authenticated devices repeat: at most one for each device and kind of entry.
    repeats: Vec<Repeats>,
    /// Devices holding the `watch_screen` permission.
    watch_allowed: BTreeSet<DeviceId>,
    /// The Live view stream's encoder (fed by [`RemoteHub::viewer_update`]).
    viewer: DeltaEncoder,
    /// A store write failed and no write has been asked for since: the next call starts
    /// with a `StoreChanged` (see [`RemoteHub::store_write_failed`]).
    store_dirty: bool,
    /// Connect proofs checked (known and unknown ids alike), for the unit tests.
    #[cfg(test)]
    proof_checks: u64,
}

/// The key a connect request for an unknown device id is checked against, so that it costs
/// the phone what a forged request for a paired id costs (one HKDF and one HMAC): the time
/// to refuse it does not tell which ids are paired. Never accepted whatever the MAC.
const UNKNOWN_DEVICE_KEY: [u8; 32] = [0x5A; 32];

impl RemoteHub {
    /// A hub with no paired devices.
    pub fn new(phone_name: &str) -> Self {
        Self::build(phone_name, StoredHub::default())
    }

    /// A hub with previously paired devices. Validated like [`DeviceStore::from_json`].
    pub fn with_store(phone_name: &str, store: DeviceStore) -> Result<Self, PersistError> {
        store.validate()?;
        Ok(Self::build(
            phone_name,
            StoredHub {
                store,
                ..StoredHub::default()
            },
        ))
    }

    fn build(phone_name: &str, stored: StoredHub) -> Self {
        let StoredHub {
            store,
            watch,
            pending,
            request_lease,
        } = stored;
        Self {
            phone_name: clean_name(phone_name),
            devices: store.devices,
            pending_devices: pending
                .into_iter()
                .map(|p| PendingDevice {
                    record: p.record,
                    check: p.check,
                    expires_at_ms: None,
                })
                .collect(),
            offer: None,
            conns: BTreeMap::new(),
            device_lockouts: BTreeMap::new(),
            requested: None,
            running: None,
            pending: None,
            own_ends: BTreeMap::new(),
            coarse_sent: None,
            seen: Seen::default(),
            // Everything below the lease may have been used before the restart.
            next_request_id: request_lease.max(1),
            request_lease,
            next_task_id: 1,
            skills: Vec::new(),
            workflows: Vec::new(),
            last_now_ms: 0,
            clock_anchor: None,
            // Everything below the lease may have been used before the restart.
            nonce_counter: store.nonce_lease,
            nonce_lease: store.nonce_lease,
            recent_connects: VecDeque::new(),
            preauth: PreAuthAudit::default(),
            repeats: Vec::new(),
            watch_allowed: watch,
            viewer: DeltaEncoder::new(),
            store_dirty: false,
            #[cfg(test)]
            proof_checks: 0,
        }
    }

    /// Restores a hub from [`RemoteHub::to_json`] output. Devices that were waiting for
    /// the owner's confirmation are still waiting (never confirmed by a restart); stores
    /// written before the confirm step load every device as confirmed.
    pub fn from_json(phone_name: &str, json: &str) -> Result<Self, PersistError> {
        let stored = DeviceStore::from_json_full(json)?;
        Ok(Self::build(phone_name, stored))
    }

    /// The shell could not write [`RemoteHub::to_json`] after a [`HubEffect::StoreChanged`]
    /// (it carried out nothing after it but closes). The leases may then be ahead of what
    /// is stored, so ids from them must not reach anyone: the question now pending (if
    /// any) stays the phone's own (no device is shown it or may answer it), and the next
    /// request id and connection counter are leased again (a new `StoreChanged` ahead of
    /// their first use, whose write the shell must succeed in before it sends what
    /// follows). Ids handed out before stay below every lease written later.
    ///
    /// Second break-it review: the state the write should have saved (a removed device, a
    /// permission turned off) must not be lost, and must not be acted on remotely while it
    /// is not saved. So the store is now *dirty*: the next call into the hub (the shell's
    /// tick at the latest, about a second later) starts its effects with a `StoreChanged`,
    /// and so on until a write succeeds (the shell reports every failure here; one write
    /// per call, no loop). And every connection closes now (returned as `Close` effects,
    /// so the shell carries them out and the hub forgets them): no device stays connected
    /// on a state the phone could not save, and none gets in before a write succeeds,
    /// because the `StoreChanged` that the next connection's call starts with comes before
    /// its hello and the shell sends nothing after a failed write. If the app is killed
    /// before any write succeeds, the last stored state loads.
    pub fn store_write_failed(&mut self) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        if let Some(p) = self.pending.as_mut() {
            // What followed the failed write was not sent, and every connection closes:
            // no device holds this question now.
            p.remote = false;
            p.notified.clear();
        }
        self.request_lease = self.next_request_id;
        self.nonce_lease = self.nonce_counter;
        self.store_dirty = true;
        let open: Vec<ConnId> = self.conns.keys().copied().collect();
        for id in open {
            self.close(id, CloseReason::Internal, &mut fx);
        }
        fx
    }

    /// Whether a store write failed and no write has been asked for since (see
    /// [`RemoteHub::store_write_failed`]).
    pub fn store_dirty(&self) -> bool {
        self.store_dirty
    }

    /// The persisted state, keys included, for the Keychain (see [`DeviceStore`]), with
    /// the `watch_screen` permissions, the devices waiting for confirmation and the
    /// request-id lease. A device paired on a connection that has not yet sent its first
    /// authenticated frame is not included.
    pub fn to_json(&self) -> Zeroizing<String> {
        DeviceStore::to_json_full(&StoredHub {
            store: self.store(),
            watch: self.watch_allowed.clone(),
            pending: self
                .pending_devices
                .iter()
                .map(|p| PendingRecord {
                    record: p.record.clone(),
                    check: p.check.clone(),
                })
                .collect(),
            request_lease: self.request_lease,
        })
    }

    /// Paired devices waiting for the owner's confirmation, in pairing order. Show each
    /// with its name and check string ("Confirm" / "Remove"): the owner confirms only when
    /// the device they paired shows the same string.
    pub fn pending_devices(&self) -> Vec<PendingDeviceInfo> {
        self.pending_devices
            .iter()
            .map(|p| PendingDeviceInfo {
                device: p.record.info(),
                check: p.check.clone(),
                expires_at_ms: p.expires_at_ms,
            })
            .collect()
    }

    /// The owner confirmed a pending device on the phone (it showed the same check string
    /// as the device they paired). It gets [`RemotePermissions::NEW_DEVICE`], exactly what
    /// a new device got before the confirm step, and its open connections are sent a
    /// `Welcome`. Persist on the returned `StoreChanged`. Only the phone's owner can call
    /// this: no message from any device leads here. [`HubError::UnknownDevice`] when no
    /// such device is pending (expired, removed, or already confirmed).
    pub fn confirm_device(
        &mut self,
        device_id: DeviceId,
        now_ms: u64,
    ) -> Result<Vec<HubEffect>, HubError> {
        // Refusals come first, before any timeout is applied: an error carries no effects to
        // the shell, so whatever ran out now (this device itself, tapped a moment too late)
        // is left for the next call, which closes its connection, tells it and logs it.
        let now = self.clock(now_ms);
        let waits = self
            .pending_devices
            .iter()
            .any(|p| p.record.id == device_id && now < p.deadline(now));
        if !waits {
            return Err(HubError::UnknownDevice);
        }
        if self.devices.len() >= MAX_DEVICES {
            return Err(HubError::TooManyDevices);
        }
        let mut fx = Vec::new();
        self.expire(now_ms, &mut fx);
        let index = self
            .pending_devices
            .iter()
            .position(|p| p.record.id == device_id);
        let Some(index) = index else {
            return Err(HubError::UnknownDevice);
        };
        let pending = self.pending_devices.remove(index);
        let record = DeviceRecord {
            permissions: RemotePermissions::NEW_DEVICE,
            ..pending.record
        };
        let info = record.info();
        self.devices.push(record);
        fx.push(HubEffect::DeviceConfirmed {
            device: info.clone(),
        });
        fx.push(HubEffect::StoreChanged);
        self.audit(None, Some(device_id), AuditEvent::DeviceConfirmed, &mut fx);
        let welcome = self.welcome(device_id, info.permissions);
        self.broadcast(&mut fx, |_, c| {
            (c.device_id == Some(device_id)).then(|| welcome.clone())
        });
        Ok(fx)
    }

    /// Wrong pairing codes tried against the open offer (0 when none is open). Show it on
    /// the pairing sheet: a count above zero means wrong codes are being tried from the
    /// network (or the owner mistyped).
    pub fn pairing_failed_attempts(&self) -> u32 {
        self.offer.as_ref().map_or(0, |o| o.wrong_codes)
    }

    /// Whether a device holds the `watch_screen` permission: it may receive the Live view
    /// (wireframes, cursor and captions; never pixels). Off by default and for devices
    /// stored before it existed; independent of `see_progress`. Kept beside
    /// [`RemotePermissions`]; change it with [`RemoteHub::set_watch_screen`].
    pub fn watch_screen(&self, device_id: DeviceId) -> bool {
        self.watch_allowed.contains(&device_id)
    }

    /// The owner turned the `watch_screen` permission on or off for a device (persist on
    /// the returned `StoreChanged`). Off stops that device's streams in this call. An
    /// unknown device or no change returns nothing.
    pub fn set_watch_screen(
        &mut self,
        device_id: DeviceId,
        allowed: bool,
        now_ms: u64,
    ) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        self.expire(now_ms, &mut fx);
        self.watch_screen_changed(device_id, allowed, &mut fx);
        fx
    }

    /// Whether `conn_id` currently receives the Live view.
    pub fn is_watching(&self, conn_id: ConnId) -> bool {
        self.watch_ref(conn_id).is_some()
    }

    /// The Live view changed: one call per driver update on the phone, after feeding it to
    /// the view (`jarvis_viewer::LiveView`), with the view's `runs()` and `timeline()`
    /// (the reducer's post-privacy state, never raw updates). The hub diffs it into deltas
    /// and queues them for every connection that watches with the permission; without
    /// `see_screen_text` the words are taken out of them (`jarvis_viewer`'s `layout`). Never
    /// blocks and never holds more than [`VIEWER_QUEUE_BYTES`] per connection (see
    /// [`crate::viewer`]).
    pub fn viewer_update(
        &mut self,
        now_ms: u64,
        run: u64,
        timeline: &ViewerTimeline,
    ) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        let now = self.expire(now_ms, &mut fx);
        let deltas = self.viewer.feed(run, timeline);
        let live: Vec<(ConnId, bool)> = self
            .watcher_ids()
            .into_iter()
            .filter(|id| self.watch_ref(*id).is_some_and(|w| !w.needs_snapshot))
            .map(|id| (id, self.may_see_words(id)))
            .collect();
        for words in [true, false] {
            let live = live.iter().filter(|(_, w)| *w == words);
            if deltas.is_empty() || live.clone().next().is_none() {
                continue;
            }
            let mut encoded = Vec::with_capacity(deltas.len());
            let mut broken = false;
            for d in &deltas {
                let bytes = if words {
                    d.encode()
                } else {
                    d.without_words().encode()
                };
                match ViewerMessage::delta(&bytes).and_then(|m| m.to_bytes()) {
                    Ok(msg) => encoded.push((d.header().class, msg)),
                    // Not expected for the encoder's deltas; leaving one out would open a
                    // gap, so resync instead.
                    Err(_) => broken = true,
                }
            }
            for (id, _) in live {
                if let Some(w) = self.watch_mut(*id) {
                    if broken {
                        w.resync();
                    }
                    for (class, msg) in &encoded {
                        w.offer(*class, msg, now);
                    }
                }
            }
        }
        self.pump_all(now, &mut fx);
        fx
    }

    /// The transport wrote `bytes` of this connection's `Send` effects (report it from the
    /// write completion). The Live view is handed out only while fewer than
    /// [`VIEWER_WINDOW_BYTES`] are unconfirmed; over-reporting only loosens that window.
    pub fn written(&mut self, conn_id: ConnId, bytes: usize, now_ms: u64) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        let now = self.expire(now_ms, &mut fx);
        if let Some(Conn {
            phase: Phase::Established { in_flight, .. },
            ..
        }) = self.conns.get_mut(&conn_id)
        {
            *in_flight = in_flight.saturating_sub(bytes);
        }
        self.pump(conn_id, now, &mut fx);
        fx
    }

    /// A copy of the persisted state, keys included.
    pub fn store(&self) -> DeviceStore {
        DeviceStore {
            devices: self.devices.clone(),
            nonce_lease: self.nonce_lease,
        }
    }

    /// The paired (confirmed) devices without keys.
    pub fn devices(&self) -> Vec<DeviceInfo> {
        self.devices.iter().map(DeviceRecord::info).collect()
    }

    /// The id of the confirmation currently pending, if any.
    pub fn pending_request_id(&self) -> Option<u64> {
        self.pending.as_ref().map(|p| p.id)
    }

    /// Whether a task is running, or was requested and not yet reported finished.
    pub fn is_busy(&self) -> bool {
        self.running.is_some() || self.requested.is_some()
    }

    /// Open connections.
    pub fn connection_count(&self) -> usize {
        self.conns.len()
    }

    /// Whether `conn_id` has completed a handshake.
    pub fn is_authenticated(&self, conn_id: ConnId) -> bool {
        matches!(
            self.conns.get(&conn_id).map(|c| &c.phase),
            Some(Phase::Established { .. })
        )
    }

    /// The device on `conn_id`, once it is one this phone keeps (paired, whether confirmed yet
    /// or not). Ask this for who is connected: the log does not say it of every connection.
    pub fn connected_device(&self, conn_id: ConnId) -> Option<DeviceId> {
        match self.conns.get(&conn_id)?.phase {
            Phase::Established {
                device_id,
                provisional: None,
                ..
            } => Some(device_id),
            _ => None,
        }
    }

    /// The hub's monotonic clock as of the last call (see the module docs): the clock
    /// that `expires_at_ms`, `at_ms` and the lockout ends are on. 0 before the first call.
    pub fn clock_ms(&self) -> u64 {
        self.last_now_ms
    }

    /// Renames a paired device (the owner edits the name on the phone). The name is
    /// cleaned like a pairing name ([`clean_name`]); a name that is empty once cleaned is
    /// [`HubError::InvalidName`]. Returns [`HubEffect::StoreChanged`] when the name
    /// changed, nothing when it is already that name.
    pub fn rename_device(
        &mut self,
        device_id: DeviceId,
        name: &str,
    ) -> Result<Vec<HubEffect>, HubError> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(HubError::InvalidName);
        }
        let dev = self
            .devices
            .iter_mut()
            .find(|d| d.id == device_id)
            .ok_or(HubError::UnknownDevice)?;
        if dev.name == name {
            return Ok(Vec::new());
        }
        dev.name = name;
        Ok(vec![HubEffect::StoreChanged])
    }

    /// End of the open offer's pairing lockout (0 when no offer is open or it was never
    /// locked). Wrong codes are counted per offer: a new offer starts unlocked.
    pub fn pairing_locked_until_ms(&self) -> u64 {
        self.offer.as_ref().map_or(0, |o| o.lockout.locked_until_ms)
    }

    /// End of the connect lockout for one device (0 when none has happened). It refuses
    /// only requests that fail the MAC check; one that proves the key is always accepted.
    pub fn device_locked_until_ms(&self, device_id: DeviceId) -> u64 {
        self.device_lockouts
            .get(&device_id)
            .map_or(0, |l| l.locked_until_ms)
    }

    /// A new mark for the phone's Bonjour announcement, by which the devices paired with it
    /// (those waiting for confirmation too) find it again when its address changed; nobody
    /// else learns anything from it (see [`crate::announce`]). Ask for a new one whenever the
    /// listener starts and whenever a device was paired or removed: a removed device does not
    /// recognise the next one. `entropy`: at least 32 fresh CSPRNG bytes.
    pub fn announcement(&self, entropy: &[u8]) -> Result<String, HubError> {
        let waiting = self.pending_devices.iter().map(|p| &p.record.key);
        crate::announce::mark(self.devices.iter().map(|d| &d.key).chain(waiting), entropy)
    }

    /// Creates a single-use pairing offer, valid for [`PAIRING_TTL_MS`]. The secret is
    /// derived from `entropy` (≥ 32 CSPRNG bytes). Replaces any open offer, and starts its
    /// wrong-code count and lockout from zero.
    pub fn open_pairing(&mut self, now_ms: u64, entropy: &[u8]) -> Result<PairingOffer, HubError> {
        let now = self.clock(now_ms);
        check_entropy(entropy)?;
        if self.device_count() >= MAX_DEVICES {
            return Err(HubError::TooManyDevices);
        }
        let secret = pairing_secret_from_entropy(entropy).map_err(|_| HubError::Crypto)?;
        let expires_at_ms = now.saturating_add(PAIRING_TTL_MS);
        let offer = PairingOffer {
            code: format_code(&secret),
            qr_payload: qr_payload(&secret),
            expires_at_ms,
        };
        self.offer = Some(Offer {
            secret,
            expires_at_ms,
            lockout: Lockout::default(),
            locked_ms: 0,
            wrong_codes: 0,
        });
        Ok(offer)
    }

    /// Withdraws the open pairing offer.
    pub fn cancel_pairing(&mut self) {
        self.offer = None;
    }

    /// Whether a pairing offer is open.
    pub fn pairing_open(&self) -> bool {
        self.offer.is_some()
    }

    /// A transport connection opened. `entropy` (≥ 32 CSPRNG bytes) seeds the phone's
    /// nonce and ephemeral key for this connection.
    pub fn connection_opened(
        &mut self,
        conn_id: ConnId,
        now_ms: u64,
        entropy: &[u8],
    ) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        let now = self.expire(now_ms, &mut fx);
        if self.conns.contains_key(&conn_id) {
            self.close(conn_id, CloseReason::DuplicateConnection, &mut fx);
            return fx;
        }
        // Handshakes that never finish must not starve the owner (break-it reviews F2 and
        // F1): they have their own places, and full ones make room by closing one picked at
        // random (not the oldest: a flood faster than the owner's round trip would always
        // close the owner's). Only a table of authenticated connections refuses.
        if self.authenticated_count() >= MAX_CONNECTIONS {
            fx.push(HubEffect::Close {
                conn_id,
                reason: CloseReason::TooManyConnections,
            });
            self.audit_preauth(
                Some(conn_id),
                None,
                AuditEvent::ConnectionRefused {
                    reason: CloseReason::TooManyConnections,
                },
                &mut fx,
            );
            return fx;
        }
        if check_entropy(entropy).is_err() {
            fx.push(HubEffect::Close {
                conn_id,
                reason: CloseReason::BadEntropy,
            });
            self.audit(
                Some(conn_id),
                None,
                AuditEvent::ConnectionRefused {
                    reason: CloseReason::BadEntropy,
                },
                &mut fx,
            );
            return fx;
        }
        if self.nonce_counter >= MAX_LEASE {
            // Out of counters (never in practice): refused rather than repeating one.
            fx.push(HubEffect::Close {
                conn_id,
                reason: CloseReason::Internal,
            });
            return fx;
        }
        if let Some(old) = self.random_handshake(entropy, now) {
            self.close(old, CloseReason::TooManyConnections, &mut fx);
        }
        // Lease the counter before using it, so a restart never reuses one.
        if self.nonce_counter >= self.nonce_lease {
            self.nonce_lease = self
                .nonce_counter
                .saturating_add(NONCE_LEASE_BLOCK)
                .min(MAX_LEASE);
            fx.push(HubEffect::StoreChanged);
        }
        let counter = self.nonce_counter;
        self.nonce_counter = self.nonce_counter.saturating_add(1);
        let Ok(eph) = Ephemeral::phone(entropy, counter, now) else {
            fx.push(HubEffect::Close {
                conn_id,
                reason: CloseReason::Internal,
            });
            return fx;
        };
        // Np || Ep, and while a pairing offer is open the commitment to this connection's
        // confirmation value (a pairing needs it, see `crypto::confirm_check`; a connect
        // ignores it, so outside an offer the hello is what it always was).
        let mut hello = Vec::with_capacity(NONCE_LEN + PUBLIC_LEN + CONFIRM_LEN);
        hello.extend_from_slice(&eph.nonce);
        hello.extend_from_slice(&eph.public);
        if self.offer.is_some() {
            hello.extend_from_slice(&confirm_commitment(&eph.confirm));
        }
        self.conns.insert(
            conn_id,
            Conn {
                opened_at_ms: now,
                last_rx_ms: now,
                reader: RecordReader::new(),
                phase: Phase::Handshake {
                    eph: Some(Box::new(eph)),
                },
                told_busy: false,
            },
        );
        fx.push(HubEffect::Send {
            conn_id,
            bytes: encode_record(Kind::ServerHello, &hello),
        });
        fx
    }

    /// The transport connection closed. Idempotent. A device paired on this connection
    /// but not yet confirmed is dropped.
    pub fn connection_closed(&mut self, conn_id: ConnId) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        if let Some(conn) = self.conns.remove(&conn_id) {
            if let Phase::Established {
                device_id,
                provisional,
                ..
            } = conn.phase
            {
                if provisional.is_some() {
                    self.audit(
                        Some(conn_id),
                        Some(device_id),
                        AuditEvent::PairingAbandoned,
                        &mut fx,
                    );
                }
                self.audit(
                    Some(conn_id),
                    Some(device_id),
                    AuditEvent::Closed {
                        reason: CloseReason::PeerClosed,
                    },
                    &mut fx,
                );
            }
        }
        fx
    }

    /// Applies timeouts: handshake and idle limits, pairing-offer expiry, and flushes the
    /// pre-authentication audit summary. Call it every few seconds; every other entry
    /// point applies it too.
    pub fn tick(&mut self, now_ms: u64) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        let now = self.expire(now_ms, &mut fx);
        // Screens held back by the Live view's rate limit.
        self.pump_all(now, &mut fx);
        fx
    }

    /// Bytes arrived on a connection. Unknown connection ids are ignored.
    pub fn receive(&mut self, conn_id: ConnId, bytes: &[u8], now_ms: u64) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        let now = self.expire(now_ms, &mut fx);
        let mut rest = bytes;
        loop {
            let Some(conn) = self.conns.get_mut(&conn_id) else {
                return fx;
            };
            let take = conn.reader.room().min(rest.len());
            let (chunk, tail) = rest.split_at_checked(take).unwrap_or((rest, &[]));
            if conn.reader.push(chunk).is_err() || (take == 0 && !rest.is_empty()) {
                self.close(conn_id, CloseReason::TooLarge, &mut fx);
                return fx;
            }
            rest = tail;
            loop {
                let Some(conn) = self.conns.get_mut(&conn_id) else {
                    return fx;
                };
                match conn.reader.next_record() {
                    Ok(Some(record)) => self.handle_record(conn_id, record, now, &mut fx),
                    Ok(None) => break,
                    Err(e) => {
                        let reason = match e {
                            RecordError::TooLarge | RecordError::BufferFull => {
                                CloseReason::TooLarge
                            }
                            RecordError::Malformed => CloseReason::AuthFailed,
                        };
                        self.close(conn_id, reason, &mut fx);
                        return fx;
                    }
                }
            }
            if rest.is_empty() {
                return fx;
            }
        }
    }

    /// Something happened on the phone.
    pub fn local_event(&mut self, now_ms: u64, event: LocalEvent) -> Vec<HubEffect> {
        let mut fx = Vec::new();
        let now = self.expire(now_ms, &mut fx);
        match event {
            LocalEvent::SessionStarted { task_id, device_id } => {
                self.session_started(task_id, device_id, &mut fx);
            }
            LocalEvent::Progress {
                progress,
                screen_text,
            } => {
                // Sixteenth review (F9): no lock-screen content ever goes to a remote
                // device. The session says when its latest observation was of the lock
                // screen (or it waits for an unlock); its screen text is dropped here,
                // whatever the shell passed.
                // Seventeenth review: nor Jarvis's own app while the run does not drive it
                // (the model saw a stub of it; a remote device sees no more).
                // Nor a screen with a field for a password or a code (the same flag), nor
                // anything while the task waits for its owner, up to the look that wait ends
                // with. The app is not named then either, nor the action before it: a sheet's
                // process says what for (Apple Pay), a denied app is nobody's business.
                let after_wait = self.seen.owner_awaited;
                let hidden = progress.screen_hidden || progress.owner_need.is_some() || after_wait;
                if progress.phase != jarvis_proto::Phase::Finished {
                    self.seen.owner_awaited = progress.owner_need.is_some();
                }
                self.seen.private_end = progress.private_end;
                let screen_text = screen_text
                    .filter(|_| !progress.screen_locked && !progress.waiting_for_unlock && !hidden);
                let app = progress.app.as_deref().filter(|_| !hidden);
                let last_action = progress.last_action.as_ref().filter(|_| !hidden);
                // Seventeenth review: a device without the screen-text permission gets no
                // detail the model chooses — no app, no action kind, no step counter, not
                // one message per step (their count and timing would be a step counter):
                // only that the task runs or waits for an unlock, when that changes.
                let waiting = progress.waiting_for_unlock;
                let coarse_changed = self.coarse_sent != Some(waiting);
                self.coarse_sent = Some(waiting);
                self.broadcast(&mut fx, |hub, c| {
                    let p = hub.permissions(c.device_id)?;
                    (c.subscribed && p.see_progress).then_some(())?;
                    if !p.see_screen_text {
                        return coarse_changed.then(|| coarse_progress(waiting));
                    }
                    Some(ServerMessage::Progress {
                        step: progress.step,
                        phase: match progress.phase {
                            // Face ID, a purchase, a password: that the task waits for its
                            // owner is all a paired device hears, never what for or where.
                            jarvis_proto::Phase::WaitingForOwner => {
                                jarvis_proto::Phase::WaitingForUser
                            }
                            phase => phase,
                        },
                        app: app.map(|a| clean_text(a, 256, false)),
                        last_action: last_action.map(|a| a.name().to_owned()),
                        screen_text: if p.see_screen_text {
                            screen_text
                                .as_deref()
                                .map(|t| redact_text(t, MAX_SCREEN_TEXT_CHARS))
                        } else {
                            None
                        },
                        waiting_for_unlock: progress.waiting_for_unlock,
                    })
                });
            }
            LocalEvent::ConfirmRequested { request } => {
                // Lease ids before using one, so a restarted hub never hands out an id an
                // old question (still on a controller's screen) carried. Once the ids run
                // out (never in practice) the question is the phone's alone: no id repeats.
                let remote = self.next_request_id < MAX_LEASE;
                if remote && self.next_request_id >= self.request_lease {
                    self.request_lease = self
                        .next_request_id
                        .saturating_add(REQUEST_LEASE_BLOCK)
                        .min(MAX_LEASE);
                    fx.push(HubEffect::StoreChanged);
                }
                let id = self.next_request_id;
                if remote {
                    self.next_request_id += 1;
                }
                // One question is open at a time: the shell resolves one before it asks the
                // next. Should it not, no device keeps the card of the older one (a device
                // that is sent only questions it may answer might not be sent this one).
                self.withdraw_pending(&mut fx);
                self.pending = Some(Pending {
                    id,
                    category: request.category,
                    phone_only: request.phone_only,
                    summary: request.summary,
                    decided: false,
                    notified: BTreeSet::new(),
                    remote,
                });
                self.broadcast_pending(&mut fx);
            }
            LocalEvent::ConfirmResolved { request_id, .. } => {
                if self.pending.as_ref().is_some_and(|p| p.id == request_id) {
                    self.withdraw_pending(&mut fx);
                }
            }
            LocalEvent::SessionFinished { task_id, outcome } => {
                self.session_finished(task_id, &outcome, &mut fx);
            }
            LocalEvent::DeviceRevoked { device_id } => self.revoke(device_id, &mut fx),
            LocalEvent::PermissionsChanged {
                device_id,
                permissions,
            } => {
                self.permissions_changed(device_id, permissions, &mut fx);
                self.pump_all(now, &mut fx);
            }
            LocalEvent::CatalogChanged { skills, workflows } => {
                self.skills = clean_catalog(skills);
                self.workflows = clean_catalog(workflows);
            }
        }
        fx
    }

    // ---- lifecycle --------------------------------------------------------------------

    fn session_started(
        &mut self,
        task_id: Option<u64>,
        device_id: Option<DeviceId>,
        fx: &mut Vec<HubEffect>,
    ) {
        let origin = match (task_id, self.requested) {
            (Some(id), Some(r)) if r.task_id == id => {
                self.requested = None;
                Some(r.origin)
            }
            // A task of a device that an earlier hub started (never a local one).
            (Some(_), _) => device_id.filter(|d| self.devices.iter().any(|p| p.id == *d)),
            _ => None,
        };
        self.running = Some(Running { task_id, origin });
        self.coarse_sent = None;
        self.seen = Seen::default();
        self.broadcast(fx, |hub, c| {
            hub.permissions(c.device_id)?;
            (c.subscribed || (origin.is_some() && c.device_id == origin))
                .then_some(ServerMessage::TaskStarted)
        });
    }

    /// The open question is no longer asked: told to every device that may have it.
    fn withdraw_pending(&mut self, fx: &mut Vec<HubEffect>) {
        let Some(p) = self.pending.take() else {
            return;
        };
        self.broadcast(fx, |_, c| {
            // A question that stayed the phone's own is not announced.
            ((p.remote && c.subscribed) || c.device_id.is_some_and(|d| p.notified.contains(&d)))
                .then_some(ServerMessage::ConfirmResolved { request_id: p.id })
        });
    }

    fn session_finished(
        &mut self,
        task_id: Option<u64>,
        outcome: &Outcome,
        fx: &mut Vec<HubEffect>,
    ) {
        let ran = self.running.is_some_and(|r| r.task_id == task_id);
        let fixed = self.seen.fixed_end(outcome.status).filter(|_| ran);
        let origin = if ran {
            let origin = self.running.take().and_then(|r| r.origin);
            self.pending = None;
            self.coarse_sent = None;
            origin
        } else if let (Some(id), Some(r)) = (task_id, self.requested) {
            if r.task_id != id {
                return;
            }
            self.requested = None;
            Some(r.origin)
        } else {
            return;
        };
        self.broadcast(fx, |hub, c| {
            let p = hub.permissions(c.device_id)?;
            // A start that came to nothing was never told to the others.
            ((ran && c.subscribed)
                || (c.told_busy && p.see_progress)
                || (origin.is_some() && c.device_id == origin))
                .then(|| finished_message(p, outcome, fixed))
        });
        for conn in self.conns.values_mut() {
            conn.told_busy = false;
        }
        if let Some(d) = origin.filter(|d| self.devices.iter().any(|p| p.id == *d)) {
            // Sent on a connection of a device that has just gone away it is heard by nobody.
            let sent = self
                .conns
                .iter()
                .filter(|(_, c)| {
                    matches!(&c.phase, Phase::Established { device_id, .. } if *device_id == d)
                })
                .max_by_key(|(_, c)| c.last_rx_ms)
                .map(|(id, _)| (*id, self.last_now_ms));
            let outcome = Outcome {
                summary: redact_text(&outcome.summary, MAX_ANSWER_CHARS),
                ..outcome.clone()
            };
            self.own_ends.insert(
                d,
                OwnEnd {
                    outcome,
                    fixed,
                    sent,
                },
            );
        }
    }

    /// Tells `device_id` on a new connection how its own task ended, if it may not have heard
    /// it yet, in the words its permissions allow now.
    fn tell_missed_end(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        perms: RemotePermissions,
        fx: &mut Vec<HubEffect>,
    ) {
        let now = self.last_now_ms;
        let Some(end) = self.own_ends.get_mut(&device_id) else {
            return;
        };
        if end.sent.is_some_and(|(conn, _)| conn == conn_id) {
            return;
        }
        end.sent = Some((conn_id, now));
        let msg = finished_message(perms, &end.outcome, end.fixed);
        self.send(conn_id, &msg, fx);
    }

    /// `device_id` said something on `conn_id`: an end that was sent there a ping interval ago
    /// or longer has been heard, and is forgotten.
    fn heard_from(&mut self, conn_id: ConnId, device_id: DeviceId, now: u64) {
        let heard = self
            .own_ends
            .get(&device_id)
            .and_then(|e| e.sent)
            .is_some_and(|(conn, at)| {
                conn == conn_id && now >= at.saturating_add(PING_INTERVAL_MS)
            });
        if heard {
            self.own_ends.remove(&device_id);
        }
    }

    fn permissions_changed(
        &mut self,
        device_id: DeviceId,
        permissions: RemotePermissions,
        fx: &mut Vec<HubEffect>,
    ) {
        let Some(dev) = self.devices.iter_mut().find(|d| d.id == device_id) else {
            return;
        };
        let before = std::mem::replace(&mut dev.permissions, permissions);
        fx.push(HubEffect::StoreChanged);
        self.audit(
            None,
            Some(device_id),
            AuditEvent::PermissionsChanged { permissions },
            fx,
        );
        for conn in self.conns.values_mut() {
            if let Phase::Established {
                device_id: d,
                subscribed,
                ..
            } = &mut conn.phase
            {
                if *d == device_id && !permissions.see_progress {
                    *subscribed = false;
                }
            }
        }
        self.broadcast(fx, |_, c| {
            (c.device_id == Some(device_id))
                .then_some(ServerMessage::PermissionsChanged { permissions })
        });
        // What the old permissions showed goes, what the new ones allow arrives.
        if before.see_screen_text && !permissions.see_screen_text {
            if let Some(msg) = self.coarse_state() {
                self.broadcast(fx, |_, c| {
                    (c.device_id == Some(device_id) && c.subscribed).then(|| msg.clone())
                });
            }
        }
        if self.pending_message(before) != self.pending_message(permissions)
            || before.see_progress != permissions.see_progress
        {
            self.show_pending_again(device_id, permissions, fx);
        }
        // The Live view starts again, with the words on the screen or without them. What waited
        // for a slow line goes: it was made for the old permissions.
        if before.see_screen_text != permissions.see_screen_text {
            for conn in self.conns.values_mut() {
                match &mut conn.phase {
                    Phase::Established {
                        device_id: d,
                        watch: Some(w),
                        ..
                    } if *d == device_id => w.resync(),
                    _ => {}
                }
            }
        }
    }

    /// The permissions of `device_id` changed while a question may be open: each of its
    /// connections gets the question as it may see it now, or loses it.
    fn show_pending_again(
        &mut self,
        device_id: DeviceId,
        perms: RemotePermissions,
        fx: &mut Vec<HubEffect>,
    ) {
        let views: Vec<(ConnId, ConnView)> = self
            .views()
            .into_iter()
            .filter(|(_, v)| v.device_id == Some(device_id))
            .collect();
        let answers = self.may_answer_pending(perms);
        if views.iter().any(|(_, v)| v.subscribed) || answers {
            for (id, view) in views {
                if view.subscribed || answers {
                    self.show_pending(id, device_id, perms, fx);
                }
            }
            return;
        }
        // It may see nothing of it any more, so it may not decline it either.
        let gone = self
            .pending
            .as_mut()
            .and_then(|p| p.notified.remove(&device_id).then_some(p.id));
        if let Some(request_id) = gone {
            for (id, _) in views {
                self.send(id, &ServerMessage::ConfirmResolved { request_id }, fx);
            }
        }
    }

    fn revoke(&mut self, device_id: DeviceId, fx: &mut Vec<HubEffect>) {
        let before = self.devices.len() + self.pending_devices.len();
        // Dropping the record zeroizes its key.
        self.devices.retain(|d| d.id != device_id);
        self.pending_devices.retain(|p| p.record.id != device_id);
        if self.devices.len() + self.pending_devices.len() == before {
            return;
        }
        self.device_lockouts.remove(&device_id);
        self.recent_connects.retain(|(d, _)| *d != device_id);
        self.watch_allowed.remove(&device_id);
        self.own_ends.remove(&device_id);
        fx.push(HubEffect::StoreChanged);
        self.flush_repeats(Some(device_id), fx);
        self.audit(None, Some(device_id), AuditEvent::Revoked, fx);
        self.close_removed(device_id, fx);
        // Stop what this device asked for, and nothing else.
        if let Some(r) = self.running.filter(|r| r.origin == Some(device_id)) {
            fx.push(HubEffect::CancelTask {
                device_id,
                task_id: r.task_id,
            });
        }
        if let Some(r) = self.requested.filter(|r| r.origin == device_id) {
            fx.push(HubEffect::CancelTask {
                device_id,
                task_id: Some(r.task_id),
            });
        }
    }

    // ---- internals -------------------------------------------------------------------

    /// Advances the hub's monotonic clock with `now_ms` and returns it.
    fn clock(&mut self, now_ms: u64) -> u64 {
        match self.clock_anchor {
            None => self.last_now_ms = now_ms,
            Some(anchor) => {
                // Forward steps count; a backward step only moves the anchor.
                self.last_now_ms = self
                    .last_now_ms
                    .saturating_add(now_ms.saturating_sub(anchor));
            }
        }
        self.clock_anchor = Some(now_ms);
        self.last_now_ms
    }

    /// When [`MAX_HANDSHAKES`] connections are in their handshake, one of them picked at
    /// random from `entropy` (see [`crate::crypto::pick_index`]); `None` while there is room.
    fn random_handshake(&self, entropy: &[u8], now: u64) -> Option<ConnId> {
        let handshakes: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|(_, c)| matches!(c.phase, Phase::Handshake { .. }))
            .map(|(id, _)| *id)
            .collect();
        if handshakes.len() < MAX_HANDSHAKES {
            return None;
        }
        let i = pick_index(entropy, self.nonce_counter, now, handshakes.len());
        handshakes.get(i).copied()
    }

    /// Connections that finished their handshake.
    fn authenticated_count(&self) -> usize {
        self.conns
            .values()
            .filter(|c| matches!(c.phase, Phase::Established { .. }))
            .count()
    }

    /// Before `conn_id` becomes an authenticated connection of `device_id`: closes that
    /// device's own oldest connections beyond its cap (a device may always replace its
    /// own, never another's). Then `false` (and `conn_id` closed) when the table of
    /// authenticated connections is still full.
    fn make_room(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        pending: bool,
        fx: &mut Vec<HubEffect>,
    ) -> bool {
        let cap = if pending {
            MAX_CONNECTIONS_PER_PENDING_DEVICE
        } else {
            MAX_CONNECTIONS_PER_DEVICE
        };
        let mut own: Vec<(u64, ConnId)> = self
            .conns
            .iter()
            .filter(|(id, c)| {
                **id != conn_id
                    && matches!(c.phase, Phase::Established { device_id: d, .. } if d == device_id)
            })
            .map(|(id, c)| (c.opened_at_ms, *id))
            .collect();
        own.sort_unstable();
        let excess = (own.len() + 1).saturating_sub(cap);
        for (_, id) in own.into_iter().take(excess) {
            self.close(id, CloseReason::TooManyConnections, fx);
        }
        if self.authenticated_count() >= MAX_CONNECTIONS {
            self.close(conn_id, CloseReason::TooManyConnections, fx);
            return false;
        }
        true
    }

    fn provisional_count(&self) -> usize {
        self.conns
            .values()
            .filter(|c| {
                matches!(
                    c.phase,
                    Phase::Established {
                        provisional: Some(_),
                        ..
                    }
                )
            })
            .count()
    }

    /// Confirmed, pending and provisional devices: what counts against [`MAX_DEVICES`].
    fn device_count(&self) -> usize {
        self.devices.len() + self.pending_devices.len() + self.provisional_count()
    }

    fn is_pending(&self, device_id: DeviceId) -> bool {
        self.pending_devices
            .iter()
            .any(|p| p.record.id == device_id)
    }

    /// `Welcome` for a device with these permissions.
    fn welcome(&self, device_id: DeviceId, perms: RemotePermissions) -> ServerMessage {
        let reveal = !perms.is_none();
        // Whether a task runs is told only to a device that is told its end too: one that
        // may see progress, or whose own task it is. Any other would show "running" for
        // ever, and it is to learn nothing about the phone's tasks (threat model (4)).
        let hears_the_end = perms.see_progress || self.runs_for(device_id);
        ServerMessage::Welcome {
            protocol_version: PROTOCOL_VERSION,
            permissions: perms,
            phone_name: reveal.then(|| self.phone_name.clone()),
            busy: (reveal && hears_the_end).then(|| self.is_busy()),
        }
    }

    /// Whether the running (or requested) task is one `device_id` asked for.
    fn runs_for(&self, device_id: DeviceId) -> bool {
        self.running.is_some_and(|r| r.origin == Some(device_id))
            || self.requested.is_some_and(|r| r.origin == device_id)
    }

    /// How the running task stands for a device that was not there when it was last told
    /// (`coarse_sent`), or that no longer may see more: `None` while nothing runs, and
    /// before the first progress of a task.
    fn coarse_state(&self) -> Option<ServerMessage> {
        self.running.and(self.coarse_sent).map(coarse_progress)
    }

    /// Removes pending devices whose confirmation time ran out (and sets the time for
    /// those restored without one).
    fn expire_pending(&mut self, now: u64, fx: &mut Vec<HubEffect>) {
        for p in &mut self.pending_devices {
            p.expires_at_ms = Some(p.deadline(now));
        }
        let expired: Vec<DeviceId> = self
            .pending_devices
            .iter()
            .filter(|p| p.expires_at_ms.is_some_and(|t| now >= t))
            .map(|p| p.record.id)
            .collect();
        for device_id in expired {
            self.pending_devices.retain(|p| p.record.id != device_id);
            self.device_lockouts.remove(&device_id);
            self.recent_connects.retain(|(d, _)| *d != device_id);
            fx.push(HubEffect::StoreChanged);
            self.flush_repeats(Some(device_id), fx);
            self.audit(None, Some(device_id), AuditEvent::PendingExpired, fx);
            self.close_removed(device_id, fx);
        }
    }

    /// Tells every open connection of a removed device so (an authenticated `Removed`,
    /// which nobody on the network can fake), then closes them.
    fn close_removed(&mut self, device_id: DeviceId, fx: &mut Vec<HubEffect>) {
        let ids: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|(_, c)| {
                matches!(c.phase, Phase::Established { device_id: d, .. } if d == device_id)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.send(id, &ServerMessage::Removed, fx);
            self.close(id, CloseReason::Revoked, fx);
        }
        // Its name is gone: nothing more is counted for it.
        self.repeats.retain(|r| r.device_id != device_id);
    }

    fn permissions(&self, device_id: Option<DeviceId>) -> Option<RemotePermissions> {
        let id = device_id?;
        self.devices
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.permissions)
    }

    fn audit(
        &mut self,
        conn_id: Option<ConnId>,
        device_id: Option<DeviceId>,
        event: AuditEvent,
        fx: &mut Vec<HubEffect>,
    ) {
        if let Some((device_id, kind)) = device_id.zip(event.repeatable()) {
            let known = |r: &&mut Repeats| r.device_id == device_id && r.kind == kind;
            if let Some(r) = self.repeats.iter_mut().find(known) {
                r.more = r.more.saturating_add(1);
                return;
            }
            self.repeats.push(Repeats {
                device_id,
                kind,
                since_ms: self.last_now_ms,
                more: 0,
            });
        }
        fx.push(HubEffect::Audit {
            entry: AuditEntry {
                at_ms: self.last_now_ms,
                conn_id,
                device_id,
                event,
                more: 0,
            },
        });
    }

    /// Logs what devices repeated, one entry for each kind: when its minute is over, and what
    /// `leaving` did at once, before it is removed and its name with it.
    fn flush_repeats(&mut self, leaving: Option<DeviceId>, fx: &mut Vec<HubEffect>) {
        let now = self.last_now_ms;
        self.repeats.retain(|r| {
            let over = now.saturating_sub(r.since_ms) >= DEVICE_AUDIT_WINDOW_MS;
            if !over && leaving != Some(r.device_id) {
                return true;
            }
            if r.more > 0 {
                fx.push(HubEffect::Audit {
                    entry: AuditEntry {
                        at_ms: now,
                        conn_id: None,
                        device_id: Some(r.device_id),
                        event: r.kind.clone(),
                        more: r.more,
                    },
                });
            }
            false
        });
    }

    /// Network-driven events before authentication: the first per window is logged, the
    /// rest are counted into one [`AuditEvent::PreAuthSuppressed`] entry.
    fn audit_preauth(
        &mut self,
        conn_id: Option<ConnId>,
        device_id: Option<DeviceId>,
        event: AuditEvent,
        fx: &mut Vec<HubEffect>,
    ) {
        self.flush_preauth(fx);
        if !self.preauth.started {
            self.preauth.started = true;
            self.preauth.window_start_ms = self.last_now_ms;
            self.preauth.suppressed = 0;
            self.audit(conn_id, device_id, event, fx);
        } else {
            self.preauth.suppressed = self.preauth.suppressed.saturating_add(1);
        }
    }

    /// Closes the pre-auth window when it has run out, emitting its summary.
    fn flush_preauth(&mut self, fx: &mut Vec<HubEffect>) {
        if self.preauth.started
            && self
                .last_now_ms
                .saturating_sub(self.preauth.window_start_ms)
                >= PREAUTH_AUDIT_WINDOW_MS
        {
            if self.preauth.suppressed > 0 {
                self.audit(
                    None,
                    None,
                    AuditEvent::PreAuthSuppressed {
                        count: self.preauth.suppressed,
                        since_ms: self.preauth.window_start_ms,
                    },
                    fx,
                );
            }
            self.preauth = PreAuthAudit::default();
        }
    }

    /// Applies the clock; returns the effective (highest seen) time.
    fn expire(&mut self, now_ms: u64, fx: &mut Vec<HubEffect>) -> u64 {
        let now = self.clock(now_ms);
        if self.store_dirty {
            // A write failed: ask for it again before anything else (see
            // `store_write_failed`). The shell reports a new failure, which marks it again.
            self.store_dirty = false;
            fx.push(HubEffect::StoreChanged);
        }
        self.flush_preauth(fx);
        self.flush_repeats(None, fx);
        if self.offer.as_ref().is_some_and(|o| now >= o.expires_at_ms) {
            self.offer = None;
            self.audit(None, None, AuditEvent::PairingExpired, fx);
        }
        self.expire_pending(now, fx);
        let expired: Vec<(ConnId, CloseReason)> = self
            .conns
            .iter()
            .filter_map(|(id, c)| match c.phase {
                Phase::Handshake { .. }
                    if now.saturating_sub(c.opened_at_ms) >= HANDSHAKE_TIMEOUT_MS =>
                {
                    Some((*id, CloseReason::HandshakeTimeout))
                }
                Phase::Established { .. }
                    if now.saturating_sub(c.last_rx_ms) >= IDLE_TIMEOUT_MS =>
                {
                    Some((*id, CloseReason::IdleTimeout))
                }
                _ => None,
            })
            .collect();
        for (id, reason) in expired {
            self.close(id, reason, fx);
        }
        now
    }

    /// Forgets the connection and emits `Close` plus an audit entry (merged per window
    /// for connections that never authenticated).
    fn close(&mut self, conn_id: ConnId, reason: CloseReason, fx: &mut Vec<HubEffect>) {
        let Some(conn) = self.conns.remove(&conn_id) else {
            return;
        };
        fx.push(HubEffect::Close { conn_id, reason });
        match conn.phase {
            Phase::Established {
                device_id,
                provisional,
                ..
            } => {
                if provisional.is_some() {
                    self.audit(
                        Some(conn_id),
                        Some(device_id),
                        AuditEvent::PairingAbandoned,
                        fx,
                    );
                }
                self.audit(
                    Some(conn_id),
                    Some(device_id),
                    AuditEvent::Closed { reason },
                    fx,
                );
            }
            Phase::Handshake { .. } => {
                self.audit_preauth(Some(conn_id), None, AuditEvent::Closed { reason }, fx);
            }
        }
    }

    fn handle_record(
        &mut self,
        conn_id: ConnId,
        record: Record,
        now: u64,
        fx: &mut Vec<HubEffect>,
    ) {
        let Some(conn) = self.conns.get(&conn_id) else {
            return;
        };
        let kind = Kind::from_byte(record.kind);
        if record.version != PROTOCOL_VERSION || kind.is_none() {
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        }
        match (&conn.phase, kind) {
            (Phase::Handshake { .. }, Some(Kind::PairRequest)) => {
                self.handle_pair(conn_id, &record.payload, now, fx);
            }
            (Phase::Handshake { .. }, Some(Kind::ConnectRequest)) => {
                self.handle_connect(conn_id, &record.payload, now, fx);
            }
            (Phase::Established { .. }, Some(Kind::Data)) => {
                self.handle_data(conn_id, &record.payload, now, fx);
            }
            _ => self.close(conn_id, CloseReason::AuthFailed, fx),
        }
    }

    /// Takes the phone's ephemeral out of a handshake-phase connection (it is used once).
    fn take_ephemeral(&mut self, conn_id: ConnId) -> Option<Box<Ephemeral>> {
        match &mut self.conns.get_mut(&conn_id)?.phase {
            Phase::Handshake { eph } => eph.take(),
            Phase::Established { .. } => None,
        }
    }

    fn handshake_mac_failed(
        &mut self,
        conn_id: ConnId,
        device: Option<DeviceId>,
        now: u64,
        fx: &mut Vec<HubEffect>,
    ) {
        let (armed, failures) = match device {
            Some(d) => {
                let lockout = self.device_lockouts.entry(d).or_default();
                (lockout.fail(now), lockout.failures)
            }
            None => match self.offer.as_mut() {
                Some(o) => {
                    o.wrong_codes = o.wrong_codes.saturating_add(1);
                    let mut armed = o.lockout.fail_capped(now, PAIR_LOCKOUT_MAX_MS);
                    if let Some(until) = armed {
                        // Within the offer's lockout budget only.
                        let left = PAIR_LOCKOUT_BUDGET_MS.saturating_sub(o.locked_ms);
                        let len = until.saturating_sub(now).min(left);
                        o.locked_ms = o.locked_ms.saturating_add(len);
                        o.lockout.locked_until_ms = now.saturating_add(len);
                        armed = (len > 0).then_some(now.saturating_add(len));
                    }
                    (armed, o.lockout.failures)
                }
                None => (None, 0),
            },
        };
        self.audit_preauth(
            Some(conn_id),
            device,
            AuditEvent::HandshakeFailed { failures },
            fx,
        );
        if let Some(until_ms) = armed {
            // Bounded: while locked, attempts are refused before any check is counted.
            self.audit(
                Some(conn_id),
                device,
                AuditEvent::LockedOut { until_ms },
                fx,
            );
        }
        self.close(conn_id, CloseReason::AuthFailed, fx);
    }

    fn handle_pair(&mut self, conn_id: ConnId, payload: &[u8], now: u64, fx: &mut Vec<HubEffect>) {
        // Lockout is decided before anything is checked or counted.
        if self.offer.as_ref().is_some_and(|o| o.lockout.locked(now)) {
            self.close(conn_id, CloseReason::LockedOut, fx);
            return;
        }
        let Some((nc, er, name, mac)) = parse_pair_request(payload) else {
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        };
        let secret = match &self.offer {
            Some(o) if now < o.expires_at_ms => o.secret.clone(),
            _ => {
                // No MAC was checked: nothing to count.
                self.close(conn_id, CloseReason::AuthFailed, fx);
                return;
            }
        };
        let Some(eph) = self.take_ephemeral(conn_id) else {
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        };
        let t = Transcript {
            np: eph.nonce,
            nc,
            ep: eph.public,
            er,
        };
        let Ok(pk) = pair_key(&secret) else {
            self.close(conn_id, CloseReason::Internal, fx);
            return;
        };
        if verify_pair_client_mac(&pk, &t, &name, &mac).is_err() {
            self.handshake_mac_failed(conn_id, None, now, fx);
            return;
        }
        // A table of authenticated connections refuses even a right code (the offer stays
        // open: the owner tries again once a connection is gone).
        if self.authenticated_count() >= MAX_CONNECTIONS {
            self.close(conn_id, CloseReason::TooManyConnections, fx);
            return;
        }
        // Authenticated: the offer is used up whatever happens next (so at most one
        // device can be paired, and so be pending, per offer).
        self.offer = None;
        if self.device_count() >= MAX_DEVICES {
            self.close(conn_id, CloseReason::TooManyDevices, fx);
            return;
        }
        let confirm = eph.confirm;
        let derived = eph.agree(&er).and_then(|dh| {
            let id = derive_device_id(&secret, &t)?;
            let key = derive_device_key(&secret, &dh, &t, &id, &name)?;
            let channel = Channel::new(Side::Phone, &key, &dh, id, &t)?;
            let mac = pair_phone_mac(&pk, &t, &name, &id)?;
            let check = confirm_check(&key, &confirm, &id, &t)?;
            Ok((id, key, channel, mac, check))
        });
        drop(eph);
        let Ok((device_id, key, channel, phone_mac, check)) = derived else {
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        };
        if self.devices.iter().any(|d| d.id == device_id) || self.is_pending(device_id) {
            self.close(conn_id, CloseReason::Internal, fx);
            return;
        }
        // Pending: no permission at all until the owner confirms it on the phone.
        let record = DeviceRecord {
            id: device_id,
            name,
            key,
            permissions: RemotePermissions::NONE,
            paired_at_ms: now,
        };
        // device_id || MAC || the confirmation value committed to in the ServerHello.
        let mut body = Vec::with_capacity(16 + MAC_LEN + CONFIRM_LEN);
        body.extend_from_slice(&device_id.0);
        body.extend_from_slice(&phone_mac);
        body.extend_from_slice(&confirm);
        self.establish(
            conn_id,
            channel,
            device_id,
            Some(Box::new(Provisional { record, check })),
            now,
        );
        fx.push(HubEffect::Send {
            conn_id,
            bytes: encode_record(Kind::PairAccept, &body),
        });
    }

    fn handle_connect(
        &mut self,
        conn_id: ConnId,
        payload: &[u8],
        now: u64,
        fx: &mut Vec<HubEffect>,
    ) {
        let Some((device_id, nc, er, mac)) = parse_connect_request(payload) else {
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        };
        // A pending device connects too (it is told only that it waits for confirmation).
        let known = self.devices.iter().find(|d| d.id == device_id).or_else(|| {
            self.pending_devices
                .iter()
                .map(|p| &p.record)
                .find(|d| d.id == device_id)
        });
        // Unknown ids are not counted against anyone, but cost the same work as a forged
        // request for a paired id (the replay scan, one HKDF, one HMAC, against a fixed key
        // that is never accepted): how fast a request is refused must not tell which ids
        // are paired.
        let (key, is_known) = match known {
            Some(dev) => (dev.key.clone(), true),
            None => (Secret32::from_bytes(UNKNOWN_DEVICE_KEY), false),
        };
        // Break-it review F1: the lockout never refuses a request that proves the key (a
        // network host that knows the id could re-arm it for ever). While locked, a request
        // is still checked (one HMAC, as for any request), and only a failure is refused
        // as locked out, without being counted.
        let locked = self
            .device_lockouts
            .get(&device_id)
            .is_some_and(|l| l.locked(now));
        let replayed = self
            .recent_connects
            .iter()
            .any(|(d, n)| *d == device_id && *n == nc);
        if is_known && replayed {
            self.close(conn_id, CloseReason::Replayed, fx);
            return;
        }
        let Some(eph) = self.take_ephemeral(conn_id) else {
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        };
        let t = Transcript {
            np: eph.nonce,
            nc,
            ep: eph.public,
            er,
        };
        let proof = self.check_connect_proof(&key, &device_id, &t, &mac);
        if !is_known {
            // Never accepted, whatever the MAC.
            drop(eph);
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        }
        let Some(ak) = proof else {
            if locked {
                self.close(conn_id, CloseReason::LockedOut, fx);
            } else {
                self.handshake_mac_failed(conn_id, Some(device_id), now, fx);
            }
            return;
        };
        self.device_lockouts.remove(&device_id);
        if self.recent_connects.len() >= RECENT_CONNECTS {
            self.recent_connects.pop_front();
        }
        self.recent_connects.push_back((device_id, nc));
        let established = eph.agree(&er).and_then(|dh| {
            let reply = connect_phone_mac(&ak, &device_id, &t)?;
            let channel = Channel::new(Side::Phone, &key, &dh, device_id, &t)?;
            Ok((reply, channel))
        });
        drop(eph);
        let Ok((reply, channel)) = established else {
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        };
        // Second break-it review F2: a device holds at most its cap of connections (one
        // while pending); a new one replaces its own oldest, never another device's.
        let pending = self.is_pending(device_id);
        if !self.make_room(conn_id, device_id, pending, fx) {
            return;
        }
        self.establish(conn_id, channel, device_id, None, now);
        fx.push(HubEffect::Send {
            conn_id,
            bytes: encode_record(Kind::ConnectAccept, &reply),
        });
        self.audit(Some(conn_id), Some(device_id), AuditEvent::Connected, fx);
    }

    /// The connect proof: the client's MAC under the device key's auth key. Returns that
    /// auth key when the MAC is right. The same work for every request (one HKDF, one
    /// HMAC), whether the id is paired or not.
    fn check_connect_proof(
        &mut self,
        key: &Secret32,
        device_id: &DeviceId,
        t: &Transcript,
        mac: &[u8],
    ) -> Option<Secret32> {
        #[cfg(test)]
        {
            self.proof_checks += 1;
        }
        let ak = auth_key(key).ok()?;
        verify_connect_client_mac(&ak, device_id, t, mac)
            .is_ok()
            .then_some(ak)
    }

    fn establish(
        &mut self,
        conn_id: ConnId,
        channel: Channel,
        device_id: DeviceId,
        provisional: Option<Box<Provisional>>,
        now: u64,
    ) {
        if let Some(conn) = self.conns.get_mut(&conn_id) {
            conn.last_rx_ms = now;
            conn.phase = Phase::Established {
                channel: Box::new(channel),
                device_id,
                provisional,
                subscribed: false,
                window_start_ms: now,
                window_count: 0,
                watch: None,
                in_flight: 0,
            };
        }
    }

    /// Keeps a device paired on this connection once it has proved it holds the key: as
    /// pending, until the owner confirms it on the phone.
    fn confirm_provisional(&mut self, conn_id: ConnId, now: u64, fx: &mut Vec<HubEffect>) -> bool {
        let Some(Conn {
            phase: Phase::Established { provisional, .. },
            ..
        }) = self.conns.get_mut(&conn_id)
        else {
            return true;
        };
        let Some(provisional) = provisional.take() else {
            return true;
        };
        let Provisional { record, check } = *provisional;
        if self.devices.len() + self.pending_devices.len() >= MAX_DEVICES
            || self.devices.iter().any(|d| d.id == record.id)
            || self.is_pending(record.id)
        {
            self.close(conn_id, CloseReason::TooManyDevices, fx);
            return false;
        }
        let info = record.info();
        let name = record.name.clone();
        self.pending_devices.push(PendingDevice {
            record,
            check,
            expires_at_ms: Some(now.saturating_add(PENDING_CONFIRM_TTL_MS)),
        });
        fx.push(HubEffect::DevicePaired {
            device: info.clone(),
        });
        fx.push(HubEffect::StoreChanged);
        self.audit(
            Some(conn_id),
            Some(info.id),
            AuditEvent::Paired { name },
            fx,
        );
        self.audit(Some(conn_id), Some(info.id), AuditEvent::Connected, fx);
        true
    }

    fn handle_data(&mut self, conn_id: ConnId, payload: &[u8], now: u64, fx: &mut Vec<HubEffect>) {
        let Some(conn) = self.conns.get_mut(&conn_id) else {
            return;
        };
        let Phase::Established {
            channel, device_id, ..
        } = &mut conn.phase
        else {
            return;
        };
        let device_id = *device_id;
        let Ok(plaintext) = channel.open(payload) else {
            self.close(conn_id, CloseReason::AuthFailed, fx);
            return;
        };
        conn.last_rx_ms = now;
        if !self.confirm_provisional(conn_id, now, fx) {
            return;
        }
        self.heard_from(conn_id, device_id, now);
        let pending = self.is_pending(device_id);
        if !pending && self.permissions(Some(device_id)).is_none() {
            self.close(conn_id, CloseReason::Revoked, fx);
            return;
        }
        let over_limit = self.count_message(conn_id, now);
        let decoded = ClientMessage::from_bytes(&plaintext);
        if let Some(count) = over_limit {
            // Cancel is never dropped while there is something to cancel.
            let cancel = !pending && matches!(decoded, Ok(ClientMessage::Cancel)) && self.is_busy();
            if !cancel {
                // One reply and one audit entry per window; the rest are dropped silently.
                if count == RATE_MAX_MESSAGES + 1 {
                    self.reject(conn_id, device_id, None, ErrorCode::RateLimited, fx);
                }
                return;
            }
        }
        if pending {
            return self.handle_pending(conn_id, device_id, decoded, fx);
        }
        match decoded {
            Ok(msg) => self.handle_message(conn_id, device_id, msg, fx),
            Err(MessageError::UnknownType(t)) if ViewerRequest::TYPES.contains(&t.as_str()) => {
                match ViewerRequest::from_bytes(&plaintext) {
                    Ok(req) => self.handle_viewer(conn_id, device_id, req, now, fx),
                    Err(_) => self.reject(conn_id, device_id, None, ErrorCode::Malformed, fx),
                }
            }
            Err(MessageError::UnknownType(t)) => {
                self.reject(conn_id, device_id, Some(t), ErrorCode::UnknownMessage, fx);
            }
            Err(MessageError::Malformed(_) | MessageError::TooLarge) => {
                self.reject(conn_id, device_id, None, ErrorCode::Malformed, fx);
            }
        }
    }

    /// A device waiting for the owner's confirmation: it is told that it waits (on
    /// `Hello`), may keep the connection alive (`Ping`), and is refused everything else
    /// (audited). It learns nothing about the phone, not even its name.
    fn handle_pending(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        decoded: Result<ClientMessage, MessageError>,
        fx: &mut Vec<HubEffect>,
    ) {
        match decoded {
            Ok(ClientMessage::Hello) => {
                self.send(conn_id, &ServerMessage::AwaitingConfirmation, fx);
            }
            Ok(ClientMessage::Ping) => self.send(conn_id, &ServerMessage::Pong, fx),
            Ok(msg) => self.deny(conn_id, device_id, msg.name(), DenyReason::NotPermitted, fx),
            Err(MessageError::UnknownType(t)) if ViewerRequest::TYPES.contains(&t.as_str()) => {
                self.viewer_deny(conn_id, device_id, &t, fx);
            }
            Err(MessageError::UnknownType(t)) => {
                self.reject(conn_id, device_id, Some(t), ErrorCode::UnknownMessage, fx);
            }
            Err(MessageError::Malformed(_) | MessageError::TooLarge) => {
                self.reject(conn_id, device_id, None, ErrorCode::Malformed, fx);
            }
        }
    }

    /// Counts one message in the connection's rate window; returns the count when it is
    /// over the limit.
    fn count_message(&mut self, conn_id: ConnId, now: u64) -> Option<u32> {
        let Some(Conn {
            phase:
                Phase::Established {
                    window_start_ms,
                    window_count,
                    ..
                },
            ..
        }) = self.conns.get_mut(&conn_id)
        else {
            return None;
        };
        if now.saturating_sub(*window_start_ms) >= RATE_WINDOW_MS {
            *window_start_ms = now;
            *window_count = 0;
        }
        *window_count = window_count.saturating_add(1);
        (*window_count > RATE_MAX_MESSAGES).then_some(*window_count)
    }

    fn handle_message(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        msg: ClientMessage,
        fx: &mut Vec<HubEffect>,
    ) {
        let Some(perms) = self.permissions(Some(device_id)) else {
            return;
        };
        let request = msg.name();
        match msg {
            ClientMessage::Hello => {
                // First how its own task ended while it was away, then what is true now: the
                // other way round it would take the old end for that of a task that runs.
                self.tell_missed_end(conn_id, device_id, perms, fx);
                let welcome = self.welcome(device_id, perms);
                self.send(conn_id, &welcome, fx);
                // A device that may answer the open question but may not subscribe has no
                // other moment to be sent it. One that may subscribe gets it then.
                if !perms.see_progress && self.may_answer_pending(perms) {
                    self.show_pending(conn_id, device_id, perms, fx);
                }
            }
            ClientMessage::Ping => self.send(conn_id, &ServerMessage::Pong, fx),
            ClientMessage::StartTask { text } => {
                if let Err(r) = self.may_start(perms) {
                    return self.deny(conn_id, device_id, request, r, fx);
                }
                let Ok(text) = task_text(&text) else {
                    return self.reject(
                        conn_id,
                        device_id,
                        Some(request.to_owned()),
                        ErrorCode::InvalidRequest,
                        fx,
                    );
                };
                let task_id = self.request_task(device_id);
                let detail = redact_text(&text, MAX_SUMMARY_CHARS);
                fx.push(HubEffect::StartTask {
                    task_id,
                    device_id,
                    text,
                });
                self.accept(conn_id, device_id, request, Some(detail), fx);
            }
            ClientMessage::RunSkill { id, args } => {
                if let Err(r) = self.may_start(perms) {
                    return self.deny(conn_id, device_id, request, r, fx);
                }
                if !self.skills.iter().any(|s| s.id == id) {
                    return self.deny(conn_id, device_id, request, DenyReason::UnknownSkill, fx);
                }
                let Some(args) = clean_args(args) else {
                    return self.reject(
                        conn_id,
                        device_id,
                        Some(request.to_owned()),
                        ErrorCode::InvalidRequest,
                        fx,
                    );
                };
                let task_id = self.request_task(device_id);
                fx.push(HubEffect::RunSkill {
                    task_id,
                    device_id,
                    id: id.clone(),
                    args,
                });
                self.accept(conn_id, device_id, request, Some(id), fx);
            }
            ClientMessage::RunWorkflow { id } => {
                if let Err(r) = self.may_start(perms) {
                    return self.deny(conn_id, device_id, request, r, fx);
                }
                if !self.workflows.iter().any(|s| s.id == id) {
                    return self.deny(conn_id, device_id, request, DenyReason::UnknownSkill, fx);
                }
                let task_id = self.request_task(device_id);
                fx.push(HubEffect::RunWorkflow {
                    task_id,
                    device_id,
                    id: id.clone(),
                });
                self.accept(conn_id, device_id, request, Some(id), fx);
            }
            ClientMessage::Cancel => {
                let task_id = match (self.running, self.requested) {
                    (Some(r), _) => r.task_id,
                    (None, Some(r)) => Some(r.task_id),
                    (None, None) => {
                        return self.deny(conn_id, device_id, request, DenyReason::NotRunning, fx)
                    }
                };
                fx.push(HubEffect::CancelTask { device_id, task_id });
                self.accept(conn_id, device_id, request, None, fx);
            }
            ClientMessage::Decision {
                request_id,
                approved,
            } => self.decide(conn_id, device_id, perms, request_id, approved, fx),
            ClientMessage::Subscribe => {
                if !perms.see_progress {
                    return self.deny(conn_id, device_id, request, DenyReason::NotPermitted, fx);
                }
                self.set_subscribed(conn_id, true);
                // How things stand now: it may have missed the last change, or show what
                // held before its connection dropped.
                if let Some(msg) = self.coarse_state() {
                    self.send(conn_id, &msg, fx);
                }
                self.show_pending(conn_id, device_id, perms, fx);
            }
            ClientMessage::Unsubscribe => self.set_subscribed(conn_id, false),
            ClientMessage::ListSkills => {
                if !perms.start_tasks {
                    return self.deny(conn_id, device_id, request, DenyReason::NotPermitted, fx);
                }
                let mut skills = self.skills.clone();
                let mut workflows = self.workflows.clone();
                // Drop entries from the end until the reply fits in one frame.
                loop {
                    let msg = ServerMessage::Skills {
                        skills: skills.clone(),
                        workflows: workflows.clone(),
                    };
                    if msg.to_bytes().is_ok() || (skills.is_empty() && workflows.is_empty()) {
                        self.send(conn_id, &msg, fx);
                        self.accept(conn_id, device_id, request, None, fx);
                        break;
                    }
                    if skills.len() >= workflows.len() {
                        skills.pop();
                    } else {
                        workflows.pop();
                    }
                }
            }
        }
    }

    fn decide(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        perms: RemotePermissions,
        request_id: u64,
        approved: bool,
        fx: &mut Vec<HubEffect>,
    ) {
        let request = "decision";
        if approved && !perms.approve {
            return self.deny(conn_id, device_id, request, DenyReason::NotPermitted, fx);
        }
        let Some(p) = self
            .pending
            .as_ref()
            .filter(|p| p.id == request_id && !p.decided && p.remote)
        else {
            return self.deny(conn_id, device_id, request, DenyReason::StaleRequest, fx);
        };
        let category = p.category;
        if approved && (p.phone_only || !remotely_approvable(category)) {
            return self.deny(
                conn_id,
                device_id,
                request,
                DenyReason::NotRemotelyApprovable,
                fx,
            );
        }
        if !approved && !p.notified.contains(&device_id) {
            // Declining needs no permission, but only a device that was shown the prompt.
            return self.deny(conn_id, device_id, request, DenyReason::NotPermitted, fx);
        }
        if let Some(p) = self.pending.as_mut() {
            p.decided = true;
        }
        fx.push(HubEffect::Decide {
            request_id,
            approved,
            category,
            device_id,
        });
        let detail = format!(
            "request {request_id} {}",
            if approved { "approved" } else { "declined" }
        );
        self.accept(conn_id, device_id, request, Some(detail), fx);
    }

    fn request_task(&mut self, origin: DeviceId) -> u64 {
        let task_id = self.next_task_id;
        self.next_task_id = self.next_task_id.saturating_add(1);
        self.requested = Some(Requested { task_id, origin });
        // The end of its task before this one is no news any more.
        self.own_ends.remove(&origin);
        task_id
    }

    fn may_start(&self, perms: RemotePermissions) -> Result<(), DenyReason> {
        if !perms.start_tasks {
            Err(DenyReason::NotPermitted)
        } else if self.is_busy() {
            Err(DenyReason::Busy)
        } else {
            Ok(())
        }
    }

    fn set_subscribed(&mut self, conn_id: ConnId, value: bool) {
        if let Some(Conn {
            phase: Phase::Established { subscribed, .. },
            ..
        }) = self.conns.get_mut(&conn_id)
        {
            *subscribed = value;
        }
    }

    fn accept(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        request: &str,
        detail: Option<String>,
        fx: &mut Vec<HubEffect>,
    ) {
        self.audit(
            Some(conn_id),
            Some(device_id),
            AuditEvent::Accepted {
                request: request.to_owned(),
                detail,
            },
            fx,
        );
    }

    fn deny(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        request: &str,
        reason: DenyReason,
        fx: &mut Vec<HubEffect>,
    ) {
        self.send(conn_id, &ServerMessage::Denied { reason }, fx);
        self.audit(
            Some(conn_id),
            Some(device_id),
            AuditEvent::Denied {
                request: request.to_owned(),
                reason,
            },
            fx,
        );
    }

    fn reject(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        request: Option<String>,
        code: ErrorCode,
        fx: &mut Vec<HubEffect>,
    ) {
        self.send(conn_id, &ServerMessage::Error { code }, fx);
        self.audit(
            Some(conn_id),
            Some(device_id),
            AuditEvent::Rejected { request, code },
            fx,
        );
    }

    /// Seals `msg` for one connection. A message too large for a frame becomes
    /// `Error { too_large }`.
    fn send(&mut self, conn_id: ConnId, msg: &ServerMessage, fx: &mut Vec<HubEffect>) {
        if let ServerMessage::Welcome { busy, .. } = msg {
            if let Some(conn) = self.conns.get_mut(&conn_id) {
                conn.told_busy = *busy == Some(true);
            }
        }
        let bytes = match msg.to_bytes() {
            Ok(b) => b,
            Err(_) => match (ServerMessage::Error {
                code: ErrorCode::TooLarge,
            })
            .to_bytes()
            {
                Ok(b) => b,
                Err(_) => return,
            },
        };
        self.seal_and_send(conn_id, &bytes, fx);
    }

    /// Seals plaintext for one connection, emits it and counts it as in flight.
    fn seal_and_send(&mut self, conn_id: ConnId, plaintext: &[u8], fx: &mut Vec<HubEffect>) {
        let Some(Conn {
            phase: Phase::Established {
                channel, in_flight, ..
            },
            ..
        }) = self.conns.get_mut(&conn_id)
        else {
            return;
        };
        match channel.seal(plaintext) {
            Ok(body) => {
                let bytes = encode_record(Kind::Data, &body);
                *in_flight = in_flight.saturating_add(bytes.len());
                fx.push(HubEffect::Send { conn_id, bytes });
            }
            Err(_) => self.close(conn_id, CloseReason::Internal, fx),
        }
    }

    fn send_viewer(&mut self, conn_id: ConnId, msg: &ViewerMessage, fx: &mut Vec<HubEffect>) {
        if let Ok(bytes) = msg.to_bytes() {
            self.seal_and_send(conn_id, &bytes, fx);
        }
    }

    // ---- Live view stream -----------------------------------------------------------

    fn watch_ref(&self, conn_id: ConnId) -> Option<&Watch> {
        match &self.conns.get(&conn_id)?.phase {
            Phase::Established { watch, .. } => watch.as_deref(),
            Phase::Handshake { .. } => None,
        }
    }

    fn watch_mut(&mut self, conn_id: ConnId) -> Option<&mut Watch> {
        match &mut self.conns.get_mut(&conn_id)?.phase {
            Phase::Established { watch, .. } => watch.as_deref_mut(),
            Phase::Handshake { .. } => None,
        }
    }

    /// Connections watching whose device still holds the permission.
    fn watcher_ids(&self) -> Vec<ConnId> {
        self.conns
            .iter()
            .filter_map(|(id, c)| match &c.phase {
                Phase::Established {
                    device_id,
                    watch: Some(_),
                    ..
                } if self.watch_allowed.contains(device_id) => Some(*id),
                _ => None,
            })
            .collect()
    }

    /// Whether the words on the screen belong in what this connection watches: they are what
    /// "See what Jarvis sees" shows, and the layout alone does not have them.
    fn may_see_words(&self, conn_id: ConnId) -> bool {
        match self.conns.get(&conn_id).map(|c| &c.phase) {
            Some(Phase::Established { device_id, .. }) => self
                .permissions(Some(*device_id))
                .is_some_and(|p| p.see_screen_text),
            _ => false,
        }
    }

    fn pump_all(&mut self, now: u64, fx: &mut Vec<HubEffect>) {
        for id in self.watcher_ids() {
            self.pump(id, now, fx);
        }
    }

    /// Hands Live view messages to the shell while the window allows: a snapshot first
    /// when one is due, then a held-back screen once it is due, then deltas in order.
    fn pump(&mut self, conn_id: ConnId, now: u64, fx: &mut Vec<HubEffect>) {
        loop {
            let step = {
                let Some(Conn {
                    phase:
                        Phase::Established {
                            watch: Some(w),
                            in_flight,
                            device_id,
                            ..
                        },
                    ..
                }) = self.conns.get_mut(&conn_id)
                else {
                    return;
                };
                if !self.watch_allowed.contains(device_id) || *in_flight >= VIEWER_WINDOW_BYTES {
                    return;
                }
                if !w.needs_snapshot && w.screen_due(now) {
                    if let Some(screen) = w.pending_screen.take() {
                        w.last_screen_ms = Some(now);
                        w.enqueue(screen);
                    }
                }
                if w.needs_snapshot {
                    PumpStep::Snapshot
                } else if let Some(msg) = w.queue.pop_front() {
                    w.queued_bytes = w.queued_bytes.saturating_sub(msg.len());
                    PumpStep::Send(msg)
                } else {
                    PumpStep::Done
                }
            };
            match step {
                PumpStep::Done => return,
                PumpStep::Send(msg) => self.seal_and_send(conn_id, &msg, fx),
                PumpStep::Snapshot => {
                    let parts = if self.may_see_words(conn_id) {
                        self.viewer.snapshot()
                    } else {
                        self.viewer.snapshot_without_words()
                    };
                    let n = u32::try_from(parts.len()).unwrap_or(u32::MAX);
                    let msgs: Vec<Vec<u8>> = parts
                        .iter()
                        .zip(0u32..)
                        .filter_map(|(d, i)| {
                            ViewerMessage::snapshot(&d.encode(), i, n)
                                .and_then(|m| m.to_bytes())
                                .ok()
                        })
                        .collect();
                    if let Some(w) = self.watch_mut(conn_id) {
                        w.queue.clear();
                        w.queued_bytes = 0;
                        w.pending_screen = None;
                        w.needs_snapshot = false;
                        // The snapshot carries the current screen.
                        w.last_screen_ms = Some(now);
                    }
                    for msg in msgs {
                        self.seal_and_send(conn_id, &msg, fx);
                    }
                }
            }
        }
    }

    fn handle_viewer(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        req: ViewerRequest,
        now: u64,
        fx: &mut Vec<HubEffect>,
    ) {
        let request = req.name();
        let allowed = self.watch_allowed.contains(&device_id);
        match req {
            ViewerRequest::StartWatching => {
                if !allowed {
                    return self.viewer_deny(conn_id, device_id, request, fx);
                }
                if let Some(Conn {
                    phase: Phase::Established { watch, .. },
                    ..
                }) = self.conns.get_mut(&conn_id)
                {
                    // A repeated start restarts the stream with a snapshot.
                    *watch = Some(Box::new(Watch {
                        needs_snapshot: true,
                        ..Watch::default()
                    }));
                }
                self.accept(conn_id, device_id, request, None, fx);
                self.pump(conn_id, now, fx);
            }
            ViewerRequest::StopWatching => {
                let was = match self.conns.get_mut(&conn_id) {
                    Some(Conn {
                        phase: Phase::Established { watch, .. },
                        ..
                    }) => watch.take().is_some(),
                    _ => false,
                };
                self.send_viewer(
                    conn_id,
                    &ViewerMessage::ViewerEnded {
                        reason: ViewerEndReason::Stopped,
                    },
                    fx,
                );
                if was {
                    self.accept(conn_id, device_id, request, None, fx);
                }
            }
            ViewerRequest::ViewerResync => {
                if !allowed {
                    return self.viewer_deny(conn_id, device_id, request, fx);
                }
                // Coalesced: one snapshot however often it is asked for.
                if let Some(w) = self.watch_mut(conn_id) {
                    w.resync();
                }
                self.pump(conn_id, now, fx);
            }
        }
    }

    /// `viewer_denied { not_permitted }`, audited like every refusal.
    fn viewer_deny(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        request: &str,
        fx: &mut Vec<HubEffect>,
    ) {
        let reason = DenyReason::NotPermitted;
        self.send_viewer(conn_id, &ViewerMessage::ViewerDenied { reason }, fx);
        self.audit(
            Some(conn_id),
            Some(device_id),
            AuditEvent::Denied {
                request: request.to_owned(),
                reason,
            },
            fx,
        );
    }

    fn watch_screen_changed(
        &mut self,
        device_id: DeviceId,
        allowed: bool,
        fx: &mut Vec<HubEffect>,
    ) {
        if !self.devices.iter().any(|d| d.id == device_id) {
            return;
        }
        let changed = if allowed {
            self.watch_allowed.insert(device_id)
        } else {
            self.watch_allowed.remove(&device_id)
        };
        if !changed {
            return;
        }
        fx.push(HubEffect::StoreChanged);
        self.audit(
            None,
            Some(device_id),
            AuditEvent::Accepted {
                request: WATCH_SCREEN_PERMISSION.to_owned(),
                detail: Some(if allowed { "on" } else { "off" }.to_owned()),
            },
            fx,
        );
        if allowed {
            return;
        }
        // Stop every stream of this device now, in this call.
        let stopped: Vec<ConnId> = self
            .conns
            .iter_mut()
            .filter_map(|(id, c)| match &mut c.phase {
                Phase::Established {
                    device_id: d,
                    watch,
                    ..
                } if *d == device_id => watch.take().map(|_| *id),
                _ => None,
            })
            .collect();
        for id in stopped {
            self.send_viewer(
                id,
                &ViewerMessage::ViewerEnded {
                    reason: ViewerEndReason::PermissionRevoked,
                },
                fx,
            );
            self.audit(
                Some(id),
                Some(device_id),
                AuditEvent::Accepted {
                    request: "stop_watching".to_owned(),
                    detail: Some("permission revoked".to_owned()),
                },
                fx,
            );
        }
    }

    /// Sends a `ConfirmPending` and records that the device was shown it.
    fn send_pending(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        msg: &ServerMessage,
        fx: &mut Vec<HubEffect>,
    ) {
        if let Some(p) = self.pending.as_mut() {
            p.notified.insert(device_id);
        }
        self.send(conn_id, msg, fx);
    }

    /// Sends the open question, if any, as a device with these permissions may see it.
    fn show_pending(
        &mut self,
        conn_id: ConnId,
        device_id: DeviceId,
        perms: RemotePermissions,
        fx: &mut Vec<HubEffect>,
    ) {
        if let Some(msg) = self.pending_message(perms) {
            self.send_pending(conn_id, device_id, &msg, fx);
        }
    }

    /// Whether a device with these permissions may approve the open question.
    fn may_answer_pending(&self, perms: RemotePermissions) -> bool {
        self.pending.as_ref().is_some_and(|p| {
            !p.decided && p.remote && !p.phone_only && perms.can_approve(p.category)
        })
    }

    fn views(&self) -> Vec<(ConnId, ConnView)> {
        self.conns
            .iter()
            .filter_map(|(id, c)| match &c.phase {
                Phase::Established {
                    device_id,
                    subscribed,
                    ..
                } => Some((
                    *id,
                    ConnView {
                        device_id: Some(*device_id),
                        subscribed: *subscribed,
                        told_busy: c.told_busy,
                    },
                )),
                Phase::Handshake { .. } => None,
            })
            .collect()
    }

    /// Sends to every authenticated connection the closure picks, with a message built
    /// for that connection's device.
    fn broadcast(
        &mut self,
        fx: &mut Vec<HubEffect>,
        build: impl Fn(&RemoteHub, ConnView) -> Option<ServerMessage>,
    ) {
        for (id, view) in self.views() {
            if let Some(msg) = build(self, view) {
                self.send(id, &msg, fx);
            }
        }
    }

    fn pending_message(&self, perms: RemotePermissions) -> Option<ServerMessage> {
        let p = self.pending.as_ref().filter(|p| !p.decided && p.remote)?;
        let can_approve = !p.phone_only && perms.can_approve(p.category);
        // A question about signing in names the account: that one is asked is all another
        // device hears, whatever it may see otherwise.
        let private = p.category == jarvis_proto::RiskCategory::Credential;
        let summary = if !private && (perms.see_screen_text || can_approve) {
            redact_text(&p.summary, MAX_SUMMARY_CHARS)
        } else {
            format!("Waiting for confirmation ({})", category_name(p.category))
        };
        Some(ServerMessage::ConfirmPending {
            request_id: p.id,
            category: p.category,
            summary,
            can_approve,
        })
    }

    fn broadcast_pending(&mut self, fx: &mut Vec<HubEffect>) {
        for (id, view) in self.views() {
            let Some(device_id) = view.device_id else {
                continue;
            };
            let Some(perms) = self.permissions(Some(device_id)) else {
                continue;
            };
            if view.subscribed || self.may_answer_pending(perms) {
                self.show_pending(id, device_id, perms, fx);
            }
        }
    }
}

/// What a broadcast closure sees of one authenticated connection.
#[derive(Debug, Clone, Copy)]
struct ConnView {
    device_id: Option<DeviceId>,
    subscribed: bool,
    told_busy: bool,
}

type PairRequest = ([u8; NONCE_LEN], [u8; PUBLIC_LEN], String, [u8; MAC_LEN]);

fn parse_pair_request(payload: &[u8]) -> Option<PairRequest> {
    let (nc, rest) = payload.split_at_checked(NONCE_LEN)?;
    let (er, rest) = rest.split_at_checked(PUBLIC_LEN)?;
    let (len, rest) = rest.split_first()?;
    let len = usize::from(*len);
    if len > MAX_DEVICE_NAME_BYTES {
        return None;
    }
    let (name, mac) = rest.split_at_checked(len)?;
    if mac.len() != MAC_LEN {
        return None;
    }
    let name = std::str::from_utf8(name).ok()?;
    if name.is_empty() || name != clean_name(name) {
        return None;
    }
    Some((
        nc.try_into().ok()?,
        er.try_into().ok()?,
        name.to_owned(),
        mac.try_into().ok()?,
    ))
}

type ConnectRequest = (DeviceId, [u8; NONCE_LEN], [u8; PUBLIC_LEN], [u8; MAC_LEN]);

fn parse_connect_request(payload: &[u8]) -> Option<ConnectRequest> {
    let (id, rest) = payload.split_at_checked(16)?;
    let (nc, rest) = rest.split_at_checked(NONCE_LEN)?;
    let (er, mac) = rest.split_at_checked(PUBLIC_LEN)?;
    if mac.len() != MAC_LEN {
        return None;
    }
    Some((
        DeviceId(id.try_into().ok()?),
        nc.try_into().ok()?,
        er.try_into().ok()?,
        mac.try_into().ok()?,
    ))
}

/// Cleans and caps skill arguments; `None` when there are too many, a name is empty or
/// collides after cleaning, or the total is too long.
fn clean_args(args: BTreeMap<String, String>) -> Option<BTreeMap<String, String>> {
    if args.len() > MAX_SKILL_ARGS {
        return None;
    }
    let mut out = BTreeMap::new();
    let mut total = 0usize;
    for (k, v) in args {
        let key = clean_text(&k, MAX_SKILL_ARG_KEY_CHARS, false);
        if key.is_empty() || out.contains_key(&key) {
            return None;
        }
        let value = clean_text(&v, MAX_SKILL_ARG_VALUE_CHARS, true);
        total = total.saturating_add(value.chars().count());
        out.insert(key, value);
    }
    (total <= MAX_SKILL_ARGS_TOTAL_CHARS).then_some(out)
}

/// What devices may list and run. A name is often the words of a task the owner typed, and the
/// id repeats it: an entry with something in either that no device is told (a card number, a
/// labelled code) is left out, so no device can run it. In the other texts it is masked.
fn clean_catalog(entries: Vec<CatalogEntry>) -> Vec<CatalogEntry> {
    let secret = |text: &str| contains_secret(&clean_text(text, usize::MAX, false));
    entries
        .into_iter()
        .filter(|e| !e.id.is_empty() && e.id.chars().count() <= MAX_ID_CHARS)
        // The id has the letters and digits of the name, and "-" between them.
        .filter(|e| !secret(&e.name) && !secret(&e.id) && !secret(&e.id.replace('-', " ")))
        .take(MAX_CATALOG_ENTRIES)
        .map(|mut e| {
            e.summary = redact_text(&e.summary, MAX_CATALOG_TEXT_CHARS);
            for p in &mut e.params {
                p.description = redact_text(&p.description, MAX_CATALOG_TEXT_CHARS);
            }
            e.cleaned()
        })
        .collect()
}

/// All that a device without the screen-text permission learns of a running task: that it
/// runs, or that it waits for an unlock.
fn coarse_progress(waiting: bool) -> ServerMessage {
    ServerMessage::Progress {
        step: 0,
        phase: if waiting {
            jarvis_proto::Phase::WaitingForUnlock
        } else {
            jarvis_proto::Phase::Acting
        },
        app: None,
        last_action: None,
        screen_text: None,
        waiting_for_unlock: waiting,
    }
}

fn category_name(c: RiskCategory) -> String {
    serde_json::to_value(c)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.replace('_', " ")))
        .unwrap_or_else(|| "unknown".to_owned())
}

/// How a task ended, in the words `perms` allow; `fixed` instead, whatever they allow, when its
/// own words are the owner's alone.
fn finished_message(
    perms: RemotePermissions,
    outcome: &Outcome,
    fixed: Option<&'static str>,
) -> ServerMessage {
    ServerMessage::Finished {
        status: outcome.status,
        summary: match fixed {
            Some(words) => words.to_owned(),
            None if perms.see_screen_text => redact_text(&outcome.summary, MAX_ANSWER_CHARS),
            None => generic_finish(outcome.status).to_owned(),
        },
    }
}

impl Seen {
    /// What every device is told of an end whose own words say what is the owner's alone: what
    /// Jarvis needed them for and where, which account, which app they deny. When nobody came,
    /// also if the session did not say so.
    fn fixed_end(self, status: OutcomeStatus) -> Option<&'static str> {
        match status {
            OutcomeStatus::Interrupted if self.owner_awaited || self.private_end => {
                Some(NOBODY_CAME)
            }
            _ => self.private_end.then(|| generic_finish(status)),
        }
    }
}

/// The end of a task that waited too long for its owner, for every device.
const NOBODY_CAME: &str = "Task stopped: it waited too long for a step only you can do";

fn generic_finish(status: OutcomeStatus) -> &'static str {
    match status {
        OutcomeStatus::Success => "Task completed",
        OutcomeStatus::Failed => "Task failed",
        OutcomeStatus::Cancelled => "Task cancelled",
        OutcomeStatus::Blocked => "Task stopped by the safety policy",
        OutcomeStatus::Interrupted => "Task interrupted (the phone stayed locked)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockout_backoff_doubles_and_caps() {
        let mut l = Lockout::default();
        for i in 0..LOCKOUT_THRESHOLD - 1 {
            assert_eq!(l.fail(1_000 + u64::from(i)), None);
        }
        assert_eq!(l.fail(1_004), Some(1_004 + LOCKOUT_BASE_MS));
        assert_eq!(l.fail(2_000), Some(2_000 + 2 * LOCKOUT_BASE_MS));
        for _ in 0..40 {
            l.fail(3_000);
        }
        assert_eq!(l.locked_until_ms, 3_000 + LOCKOUT_MAX_MS);
        // Forgotten after a quiet period.
        l.fail(3_000 + FAILURE_MEMORY_MS);
        assert_eq!(l.failures, 1);
    }

    #[test]
    fn a_task_is_counted_as_the_hub_would_start_it() {
        assert_eq!(
            task_text("  Turn off\n\tWi-Fi \u{202E}"),
            Ok("Turn off Wi-Fi".into())
        );
        assert_eq!(task_text(" \u{200B}\n"), Err(TaskTextProblem::Empty));
        // Characters, not bytes; and what cleaning drops does not count.
        let longest = "é".repeat(MAX_TASK_TEXT_CHARS);
        assert_eq!(task_text(&format!("  {longest}\n\n")), Ok(longest.clone()));
        assert_eq!(
            task_text(&format!("{longest}é")),
            Err(TaskTextProblem::TooLong {
                chars: MAX_TASK_TEXT_CHARS + 1
            })
        );
    }

    #[test]
    fn skill_args_are_cleaned_and_bounded() {
        let mut a = BTreeMap::new();
        a.insert(
            "msg\u{202E}".to_owned(),
            format!("hi\u{0}\u{202E}{}", "x".repeat(5_000)),
        );
        let out = clean_args(a).unwrap();
        let v = &out["msg"];
        assert_eq!(v.chars().count(), MAX_SKILL_ARG_VALUE_CHARS);
        assert!(!v.contains('\u{0}') && !v.contains('\u{202E}'));
        let many: BTreeMap<String, String> = (0..=MAX_SKILL_ARGS)
            .map(|i| (format!("k{i}"), "v".into()))
            .collect();
        assert!(clean_args(many).is_none());
        let big: BTreeMap<String, String> = (0..3)
            .map(|i| (format!("k{i}"), "v".repeat(2_000)))
            .collect();
        assert!(clean_args(big).is_none());
        let mut clash = BTreeMap::new();
        clash.insert("a".to_owned(), "1".to_owned());
        clash.insert("a\u{200B}".to_owned(), "2".to_owned());
        assert!(clean_args(clash).is_none());
    }

    #[test]
    fn rename_device_cleans_and_persists() {
        let id = DeviceId([1; 16]);
        let store = DeviceStore {
            devices: vec![DeviceRecord {
                id,
                name: "Mac".into(),
                key: crate::crypto::Secret32::from_bytes([9; 32]),
                permissions: RemotePermissions::NEW_DEVICE,
                paired_at_ms: 1,
            }],
            nonce_lease: 0,
        };
        let mut hub = RemoteHub::with_store("Phone", store).unwrap();
        assert_eq!(hub.clock_ms(), 0);
        assert_eq!(
            hub.rename_device(id, "  Work\u{202E} Mac \n"),
            Ok(vec![HubEffect::StoreChanged])
        );
        assert_eq!(hub.devices()[0].name, "Work Mac");
        assert_eq!(hub.rename_device(id, "Work Mac"), Ok(vec![]));
        assert_eq!(
            hub.rename_device(id, " \u{200B} "),
            Err(HubError::InvalidName)
        );
        assert_eq!(
            hub.rename_device(DeviceId([2; 16]), "x"),
            Err(HubError::UnknownDevice)
        );
        hub.tick(42);
        assert_eq!(hub.clock_ms(), 42);
    }

    fn test_entropy(seed: u64) -> [u8; 32] {
        let mut out = [0u8; 32];
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        for b in &mut out {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x.to_be_bytes()[4];
        }
        out
    }

    /// Runs one connect handshake with `creds` on connection `conn`; returns the hub's
    /// effects for the client's request.
    fn connect_once(
        hub: &mut RemoteHub,
        conn: ConnId,
        creds: crate::client::ClientCredentials,
    ) -> Vec<HubEffect> {
        let fx = hub.connection_opened(conn, 1_000, &test_entropy(conn));
        let hello: Vec<u8> = fx
            .iter()
            .filter_map(|e| match e {
                HubEffect::Send { conn_id, bytes } if *conn_id == conn => Some(bytes.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        let mut client =
            crate::client::RemoteClient::connect(creds, &test_entropy(conn + 1_000)).unwrap();
        let mut out = Vec::new();
        for ev in client.receive(&hello).unwrap() {
            if let crate::client::ClientEvent::Send { bytes } = ev {
                out.extend(hub.receive(conn, &bytes, 1_000));
            }
        }
        out
    }

    /// Second break-it review (timing): a connect request for an unknown device id runs
    /// the same proof check (HKDF + HMAC) as a forged one for a paired id, and is refused
    /// the same way, never accepted.
    #[test]
    fn an_unknown_device_id_costs_the_same_proof_check_as_a_forged_one() {
        let id = DeviceId([1; 16]);
        let store = DeviceStore {
            devices: vec![DeviceRecord {
                id,
                name: "Mac".into(),
                key: Secret32::from_bytes([9; 32]),
                permissions: RemotePermissions::NEW_DEVICE,
                paired_at_ms: 1,
            }],
            nonce_lease: 0,
        };
        let mut hub = RemoteHub::with_store("Phone", store).unwrap();
        let unknown = crate::client::ClientCredentials {
            device_id: DeviceId([3; 16]),
            device_key: Secret32::from_bytes([9; 32]),
        };
        let fx = connect_once(&mut hub, 10, unknown);
        assert_eq!(hub.proof_checks, 1, "no proof check for an unknown id");
        assert!(fx.contains(&HubEffect::Close {
            conn_id: 10,
            reason: CloseReason::AuthFailed
        }));
        // Even a request whose MAC is right for the fixed key is refused.
        let fixed = crate::client::ClientCredentials {
            device_id: DeviceId([4; 16]),
            device_key: Secret32::from_bytes(UNKNOWN_DEVICE_KEY),
        };
        let fx = connect_once(&mut hub, 11, fixed);
        assert_eq!(hub.proof_checks, 2);
        assert!(fx.contains(&HubEffect::Close {
            conn_id: 11,
            reason: CloseReason::AuthFailed
        }));
        assert!(!hub.is_authenticated(11));
        // A forged request for the paired id: one check too.
        let forged = crate::client::ClientCredentials {
            device_id: id,
            device_key: Secret32::from_bytes([7; 32]),
        };
        let fx = connect_once(&mut hub, 12, forged);
        assert_eq!(hub.proof_checks, 3);
        assert!(fx.contains(&HubEffect::Close {
            conn_id: 12,
            reason: CloseReason::AuthFailed
        }));
        // The right key gets in after one check.
        let owner = crate::client::ClientCredentials {
            device_id: id,
            device_key: Secret32::from_bytes([9; 32]),
        };
        connect_once(&mut hub, 13, owner);
        assert_eq!(hub.proof_checks, 4);
        assert!(hub.is_authenticated(13));
    }

    // The checks below stand behind another one that already refuses the case (named in each
    // test), so no message from outside reaches them. They are tested directly: the day the
    // outer check changes, they must hold alone.

    fn sent(fx: &[HubEffect], conn: ConnId) -> Vec<u8> {
        fx.iter()
            .filter_map(|e| match e {
                HubEffect::Send { conn_id, bytes } if *conn_id == conn => Some(bytes.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    fn close_reason(fx: &[HubEffect]) -> Option<CloseReason> {
        fx.iter().find_map(|e| match e {
            HubEffect::Close { reason, .. } => Some(*reason),
            _ => None,
        })
    }

    /// A phone with an open offer, a controller that knows the code, and the pairing
    /// request it sent on connection 1 (the phone has not read it yet). The same every time.
    fn about_to_pair() -> (RemoteHub, crate::client::RemoteClient, Vec<u8>) {
        let mut hub = RemoteHub::new("Phone");
        let offer = hub.open_pairing(1_000, &test_entropy(1)).unwrap();
        let hello = sent(&hub.connection_opened(1, 1_000, &test_entropy(2)), 1);
        let mut client =
            crate::client::RemoteClient::pair(&offer.code, "Mac", &test_entropy(3)).unwrap();
        let events = client.receive(&hello).unwrap();
        let [crate::client::ClientEvent::Send { bytes }] = &events[..] else {
            panic!("{events:?}")
        };
        (hub, client, bytes.clone())
    }

    /// The controller's first message after the phone accepted the pairing.
    fn first_message(client: &mut crate::client::RemoteClient, accept: &[u8]) -> Vec<u8> {
        client
            .receive(accept)
            .unwrap()
            .into_iter()
            .find_map(|e| match e {
                crate::client::ClientEvent::Send { bytes } => Some(bytes),
                _ => None,
            })
            .unwrap()
    }

    fn known_device(id: DeviceId) -> DeviceRecord {
        DeviceRecord {
            id,
            name: "The owner's Mac".into(),
            key: Secret32::from_bytes([9; 32]),
            permissions: RemotePermissions::NEW_DEVICE,
            paired_at_ms: 1,
        }
    }

    fn waiting(record: DeviceRecord) -> PendingDevice {
        PendingDevice {
            record,
            check: "123 456".into(),
            expires_at_ms: Some(u64::MAX),
        }
    }

    fn some_id(n: usize) -> DeviceId {
        DeviceId([u8::try_from(n).unwrap() + 100; 16])
    }

    /// Hidden by `expire`, which every entry point runs first and which drops the offer.
    #[test]
    fn a_right_code_after_its_time_pairs_nothing() {
        let (mut hub, _, request) = about_to_pair();
        let ends = hub.offer.as_ref().unwrap().expires_at_ms;
        let mut fx = Vec::new();
        hub.handle_pair(1, &request[6..], ends, &mut fx);
        assert_eq!(close_reason(&fx), Some(CloseReason::AuthFailed));
        assert!(sent(&fx, 1).is_empty());
        let (mut hub, _, request) = about_to_pair();
        let mut fx = Vec::new();
        hub.handle_pair(1, &request[6..], ends - 1, &mut fx);
        assert_eq!(close_reason(&fx), None);
    }

    /// Hidden by the id itself: 16 bytes from the code and both nonces never repeat. If one
    /// did, the device that has it keeps its key.
    #[test]
    fn a_new_device_never_takes_the_id_of_a_known_one() {
        let (mut hub, mut client, request) = about_to_pair();
        first_message(&mut client, &sent(&hub.receive(1, &request, 1_000), 1));
        let id = client.credentials().unwrap().device_id;
        for confirmed in [true, false] {
            // Known when the pairing request comes.
            let (mut hub, _, request) = about_to_pair();
            if confirmed {
                hub.devices.push(known_device(id));
            } else {
                hub.pending_devices.push(waiting(known_device(id)));
            }
            let fx = hub.receive(1, &request, 1_000);
            assert_eq!(close_reason(&fx), Some(CloseReason::Internal));
            // Known only when its first message comes.
            let (mut hub, mut client, request) = about_to_pair();
            let accept = sent(&hub.receive(1, &request, 1_000), 1);
            if confirmed {
                hub.devices.push(known_device(id));
            } else {
                hub.pending_devices.push(waiting(known_device(id)));
            }
            let fx = hub.receive(1, &first_message(&mut client, &accept), 1_000);
            assert_eq!(close_reason(&fx), Some(CloseReason::TooManyDevices));
            assert_eq!(hub.devices.len() + hub.pending_devices.len(), 1);
        }
    }

    /// Hidden by `device_count`, which counts the device in the middle of pairing too, so
    /// the table cannot fill up behind its back.
    #[test]
    fn a_device_whose_place_is_gone_is_not_kept() {
        for confirmed in [0, 1, MAX_DEVICES - 1, MAX_DEVICES] {
            let (mut hub, mut client, request) = about_to_pair();
            let accept = sent(&hub.receive(1, &request, 1_000), 1);
            hub.devices
                .extend((0..confirmed).map(|n| known_device(some_id(n))));
            hub.pending_devices
                .extend((confirmed..MAX_DEVICES).map(|n| waiting(known_device(some_id(n)))));
            let fx = hub.receive(1, &first_message(&mut client, &accept), 1_000);
            assert_eq!(close_reason(&fx), Some(CloseReason::TooManyDevices));
            assert_eq!(hub.devices.len() + hub.pending_devices.len(), MAX_DEVICES);
        }
    }

    /// Hidden by pairing, which counts the waiting devices against the limit.
    #[test]
    fn the_owner_cannot_confirm_a_device_beyond_the_limit() {
        let mut hub = RemoteHub::new("Phone");
        hub.devices
            .extend((0..MAX_DEVICES).map(|n| known_device(some_id(n))));
        hub.pending_devices
            .push(waiting(known_device(DeviceId([1; 16]))));
        assert_eq!(
            hub.confirm_device(DeviceId([1; 16]), 1_000),
            Err(HubError::TooManyDevices)
        );
        assert_eq!(hub.devices.len(), MAX_DEVICES);
        hub.devices.pop();
        assert!(hub.confirm_device(DeviceId([1; 16]), 1_000).is_ok());
    }

    /// Hidden by `watch_screen_changed`, which ends the device's streams in the same call.
    #[test]
    fn a_stream_without_the_permission_is_not_fed() {
        let id = DeviceId([1; 16]);
        let store = DeviceStore {
            devices: vec![known_device(id)],
            nonce_lease: 0,
        };
        let mut hub = RemoteHub::with_store("Phone", store).unwrap();
        connect_once(
            &mut hub,
            13,
            crate::client::ClientCredentials {
                device_id: id,
                device_key: Secret32::from_bytes([9; 32]),
            },
        );
        if let Some(Conn {
            phase: Phase::Established { watch, .. },
            ..
        }) = hub.conns.get_mut(&13)
        {
            *watch = Some(Box::default());
        }
        assert!(hub.is_watching(13));
        assert_eq!(hub.watcher_ids(), Vec::<ConnId>::new());
        hub.watch_allowed.insert(id);
        assert_eq!(hub.watcher_ids(), vec![13]);
    }

    /// Screens come at most every 250 ms: one is held back. When a new run begins, a screen
    /// held back from the old run must not follow it.
    #[test]
    fn a_new_run_drops_the_screen_held_back_from_the_old_one() {
        let mut w = Watch::default();
        w.offer(DeltaClass::Side, b"screen 1", 1_000);
        w.offer(DeltaClass::Side, b"screen 2", 1_100);
        assert_eq!(w.pending_screen.as_deref(), Some(&b"screen 2"[..]));
        w.offer(DeltaClass::Reset, b"new run", 1_150);
        assert_eq!(w.pending_screen, None);
        assert_eq!(w.queue, [b"screen 1".to_vec(), b"new run".to_vec()]);
    }
}
