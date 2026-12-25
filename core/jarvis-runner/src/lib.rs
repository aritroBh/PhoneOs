//! Jarvis's own runner protocol: the loopback channel between the Jarvis app (client) and
//! the Jarvis XCUITest runner process (server) that reads typed UI trees and performs
//! commands on the phone.
//!
//! Sans-IO: the shell moves bytes over its own transport (a TCP connection on 127.0.0.1),
//! supplies fresh CSPRNG entropy for each connection, and carries out what the channels
//! return. Nothing here does I/O, spawns threads, reads a clock or panics on any input.
//!
//! # Threat model
//!
//! * **Loopback is shared.** Every app installed on the phone can connect to a loopback
//!   port, and can bind the runner's port first. So (a) a stranger may send bytes to the
//!   runner, and (b) a stranger may pose as the runner and serve forged "typed" trees to
//!   Jarvis. Both must fail: the typed tree is what the core's safety gate trusts.
//! * **Both sides hold one 32-byte pre-shared key**, the lasting key. Whoever lacks it can
//!   connect, but learns nothing and makes neither side act: the server proves the key before
//!   the client sends any request, the client proves it before the server accepts one, and
//!   every later byte is under an AEAD tag.
//! * **How they come to it.** The runner makes a launch key and hands it to Jarvis in the
//!   environment of a start (`docs/JARVIS-RUNNER.md`). XCTest writes every launch down with its
//!   environment, so that key has to be worth nothing by the time somebody reads the record:
//!   it is good for one handshake, and the lasting key both sides keep comes out of that
//!   handshake. A side may hold a key of each kind; a key never counts as the other kind.
//! * **Recordings are useless.** Keys are derived per connection from a nonce of each
//!   side, so a recorded session replayed into a new connection fails at its first MAC.
//!   Inside a connection every frame carries a strict per-direction counter: replayed,
//!   reordered, dropped-then-resumed and cross-direction frames all fail.
//! * **Out of scope.** A compromised phone, a stolen key, denial of service (a
//!   stranger can squat the port, or crowd it with connections; the client then says so),
//!   and somebody who reads a launch key and uses it in the moment before Jarvis does.
//!
//! # Wire format
//!
//! ```text
//! frame        = length (u32 BE, of body) || body          1 <= length <= limit
//! ClientHello  = 0x01 || "JRUN" || version || Nc (32) || name of the lasting key (16) || name of the launch key (16)
//! ServerHello  = 0x02 || "JRUN" || version || Ns (32) || mac_s (32)
//! ClientFinish = 0x03 || mac_c (32)
//! Data         = 0x10 || counter (u64 BE) || ChaCha20-Poly1305(plaintext) || tag (16)
//! ```
//!
//! Key schedule (HKDF-SHA256, HMAC-SHA256, labels are part of the protocol):
//!
//! ```text
//! name  = HKDF(salt = "jarvis-runner v1 name" || Nc, ikm = key, info = "lasting" or "launch")
//! th    = "JRUN" || version || Nc || both names || Ns
//! prk   = HKDF-Extract(salt = "jarvis-runner v1" || Nc || Ns, ikm = lasting key)
//!      or HKDF-Extract(salt = "jarvis-runner v1 launch" || Nc || Ns, ikm = launch key)
//! k_mac = Expand(prk, "mac"); k_c2s = Expand(prk, "client-to-server"); k_s2c = Expand(prk, "server-to-client")
//! next  = Expand(prk, "lasting-key")          the new lasting key; from a launch key only
//! mac_s = HMAC(k_mac, "server-finished" || th);   mac_c = HMAC(k_mac, "client-finished" || th)
//! nonce = direction (0x43 client→server, 0x53 server→client) || 0 0 0 || counter (u64 BE)
//! aad   = "JRUN" || version || 0x10 || counter (u64 BE)
//! ```
//!
//! The names tell the server which of its two keys to prove. They are different in every hello
//! and say nothing to anyone without the keys; a key the client does not have gets a random
//! name. A name that was changed on the way breaks both proofs, because the names are in `th`.
//!
//! Before authentication a side accepts only frames of the exact handshake size, so a
//! stranger cannot make it buffer more than a few dozen bytes. The plaintext of a data
//! frame is one message ([`message`]): `kind || request id (u64 BE) || body`, a compact
//! binary encoding of exactly the `PhoneRunner` surface over the `jarvis-proto` types. A
//! request also carries `not_after_ms` after its id: the server refuses (and closes on) a
//! request it receives after that instant of the shell's shared uptime clock, so a request
//! held back and delivered late is never carried out. The server's clock never runs
//! backwards: it keeps the latest `now_ms` it was given.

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

pub mod channel;
pub mod crypto;
pub mod error;
pub mod frame;
pub mod message;
mod wire;

pub use channel::{ClientEvent, RunnerClientChannel, RunnerServerChannel, ServerEvent};
pub use error::{MessageError, RunnerError};
pub use message::{LockState, Reply, ReplyKind, Request, Screenshot, Snapshot};

/// Protocol version, carried in both hellos and bound into every MAC and AEAD tag.
///
/// Version 2 (twenty-first review) added `not_after_ms` to every request; version 3 (review
/// pass 31, L1) added `tree_cut` to every snapshot (a tree past a bound is cut and flagged,
/// never refused); version 4 added [`Reply::Busy`], [`Request::StayAwake`], the launch key, the
/// names in the client's hello and a node's `filled` mark (a secure field holds something);
/// version 5 added the command that touches a key of the keyboard. A peer of another version is
/// refused in the hello; nothing is negotiated.
pub const PROTOCOL_VERSION: u8 = 5;
/// Length of a pre-shared key, in bytes.
pub const KEY_LEN: usize = 32;
/// Least entropy the shell passes per connection, in bytes.
pub const MIN_ENTROPY_LEN: usize = 32;
/// Largest client→server frame body (requests are small; a long `type_text` fits).
pub const MAX_CLIENT_FRAME: usize = 256 * 1024;
/// Largest server→client frame body (a snapshot with a full-resolution PNG fits).
pub const MAX_SERVER_FRAME: usize = 16 * 1024 * 1024;
/// Largest screenshot carried, in bytes.
pub const MAX_SCREENSHOT_BYTES: usize = 15 * 1024 * 1024;
/// Most nodes in one tree: the encoder writes the first this many in pre-order and flags the
/// cut (`Snapshot::tree_cut`); the decoder refuses more (no encoder sends them).
pub const MAX_TREE_NODES: usize = 100_000;
/// Deepest tree (the root is depth 1): the core's one bound (`jarvis_proto::MAX_TREE_DEPTH`),
/// cut there by the encoder (flagged, `Snapshot::tree_cut`), refused beyond it by the decoder.
pub const MAX_TREE_DEPTH: usize = jarvis_proto::MAX_TREE_DEPTH;
/// Most notes in one snapshot.
pub const MAX_NOTES: usize = 256;
