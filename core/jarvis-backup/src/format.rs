//! The bytes of a backup file.
//!
//! ```text
//! offset  bytes
//!      0      8  "JARVISBK"
//!      8      2  format version, 1
//!     10      1  protection: 0 none, 1 passphrase
//!     11      1  0
//!     12     12  Argon2id's memory in KiB, passes, lanes (4 bytes each)
//!     24     16  salt
//!     40     12  nonce
//!     52      4  length of the content before encryption
//!     56      …  the content; with a passphrase encrypted, and 16 bytes longer (the tag)
//!      …     32  SHA-256 of everything before it
//! ```
//!
//! Without a passphrase the bytes from 12 to 51 are 0. Numbers are big endian. The content:
//!
//! ```text
//!      0      4  length of the list
//!      4      …  the list, JSON: {"made_ms":…,"app":"…","parts":[{"kind","version","bytes","sha256"},…]}
//!      …      …  the parts one after the other, as the list says
//! ```
//!
//! **What stays the same in every later format**: the first ten bytes, and the SHA-256 over
//! everything before it at the end. So any version of Jarvis can tell a damaged file from one
//! that is newer than itself.
//!
//! **Reading is done in this order**, and stops at the first thing that is wrong: how long the
//! file is, its first bytes, its version, whether it is all there, its checksum, what the
//! passphrase would cost, the passphrase, the list, and for each part its checksum and its
//! size. Nothing is parsed before its size is known to be harmless. The checksum is no
//! protection against somebody who changes a file on purpose (they write a new one); only the
//! passphrase is. It is there to tell "damaged" from "wrong passphrase".

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::crypt::{self, Cost, NONCE_LEN, SALT_LEN, TAG_LEN};
use crate::error::BackupError;
use crate::part::{Part, PartKind};
use crate::scan::{self, Limits};

const MAGIC: [u8; 8] = *b"JARVISBK";
/// The format this build writes, and the newest it reads.
pub const FORMAT_VERSION: u16 = 1;
const HEADER_LEN: usize = 56;
const CHECKSUM_LEN: usize = 32;
/// Most bytes of content. A full set of stores is 1 to 3 MB; this leaves room, and a phone
/// that also holds a model in memory can still read it.
pub const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
/// Most bytes of a file. A longer one is refused by its length alone.
pub const MAX_FILE_BYTES: usize = HEADER_LEN + MAX_BODY_BYTES + TAG_LEN + CHECKSUM_LEN;

/// The list has one short entry per part, and there are few kinds of parts.
const LIST_LIMITS: Limits = Limits {
    bytes: 16 * 1024,
    values: 200,
};
/// Most parts, those of a later version included.
const MAX_PARTS: usize = 32;
/// Longest name of a part and longest version text.
const MAX_NAME_CHARS: usize = 24;

const UNPROTECTED: u8 = 0;
const PASSPHRASE: u8 = 1;

/// How a new file is protected.
#[derive(Clone, Copy)]
pub enum Protection<'a> {
    /// Anyone who has the file can read and change it. Only after the owner was told so.
    None,
    /// Encrypted with this passphrase.
    Passphrase(&'a str),
}

/// What a file says about its making. Whoever makes a file can write anything here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// When, by the clock of the phone it was made on, in milliseconds since 1970.
    pub at_ms: u64,
    /// By which version of Jarvis.
    pub app: String,
}

/// What a file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    /// When and by what it was made.
    pub made: Made,
    /// The parts this version reads, in the file's order, no kind twice.
    pub parts: Vec<Part>,
    /// Parts of a known kind in a later version than this build reads.
    pub newer: Vec<PartKind>,
    /// How many parts are of a kind this version does not know.
    pub unknown: usize,
}

/// What can be said about a file without its passphrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peek {
    /// Whether it needs a passphrase.
    pub encrypted: bool,
}

#[derive(Serialize, Deserialize)]
struct List {
    made_ms: u64,
    app: String,
    parts: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    kind: String,
    version: u32,
    bytes: u32,
    sha256: String,
}

fn malformed(what: &'static str) -> BackupError {
    BackupError::Malformed { what }
}

/// Reads bytes from the front, never past the end.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_be_bytes)
    }
}

struct Header {
    protection: u8,
    cost: Cost,
    salt: [u8; SALT_LEN],
    nonce: [u8; NONCE_LEN],
    body_len: u32,
}

impl Header {
    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN);
        out.extend(MAGIC);
        out.extend(FORMAT_VERSION.to_be_bytes());
        out.push(self.protection);
        out.push(0);
        out.extend(self.cost.memory_kib.to_be_bytes());
        out.extend(self.cost.passes.to_be_bytes());
        out.extend(self.cost.lanes.to_be_bytes());
        out.extend(self.salt);
        out.extend(self.nonce);
        out.extend(self.body_len.to_be_bytes());
        out
    }

    /// Reads what follows the magic and the version.
    fn read(cursor: &mut Cursor<'_>) -> Option<(Header, u8)> {
        let [protection, reserved] = cursor.array()?;
        let header = Header {
            protection,
            cost: Cost {
                memory_kib: cursor.u32()?,
                passes: cursor.u32()?,
                lanes: cursor.u32()?,
            },
            salt: cursor.array()?,
            nonce: cursor.array()?,
            body_len: cursor.u32()?,
        };
        Some((header, reserved))
    }

    fn encrypted(&self) -> bool {
        self.protection == PASSPHRASE
    }

    /// Every field that says nothing without a passphrase is 0 then.
    fn is_plain(&self) -> bool {
        self.cost
            == Cost {
                memory_kib: 0,
                passes: 0,
                lanes: 0,
            }
            && self.salt == [0; SALT_LEN]
            && self.nonce == [0; NONCE_LEN]
    }
}

/// A file whose length, version and checksum are right.
struct Whole<'a> {
    header: Header,
    /// The first [`HEADER_LEN`] bytes, which the encryption protects too.
    head: &'a [u8],
    /// The content, encrypted or not.
    content: &'a [u8],
}

impl<'a> Whole<'a> {
    fn read(file: &'a [u8]) -> Result<Self, BackupError> {
        if file.len() > MAX_FILE_BYTES {
            return Err(BackupError::TooLarge);
        }
        let mut cursor = Cursor(file);
        let magic = cursor.take(MAGIC.len().min(file.len())).unwrap_or_default();
        if magic.is_empty() || !MAGIC.starts_with(magic) {
            return Err(BackupError::NotABackup);
        }
        let version = cursor
            .array()
            .map(u16::from_be_bytes)
            .ok_or(BackupError::CutShort)?;
        let (before, checksum) = file
            .len()
            .checked_sub(CHECKSUM_LEN)
            .and_then(|at| file.split_at_checked(at))
            .ok_or(BackupError::CutShort)?;
        let whole = Sha256::digest(before).as_slice() == checksum;
        if version != FORMAT_VERSION {
            // Its layout is not known; its first and last bytes are.
            return Err(if whole && version > FORMAT_VERSION {
                BackupError::NewerFormat { found: version }
            } else {
                BackupError::Damaged
            });
        }
        let (header, reserved) = Header::read(&mut cursor).ok_or(BackupError::CutShort)?;
        let tag = if header.encrypted() { TAG_LEN } else { 0 };
        let content_len = usize::try_from(header.body_len)
            .ok()
            .and_then(|n| n.checked_add(tag))
            .ok_or(BackupError::Damaged)?;
        // What is left holds the content and the checksum.
        let there = cursor.0.len();
        if there < content_len.saturating_add(CHECKSUM_LEN) {
            return Err(BackupError::CutShort);
        }
        if !whole || there != content_len + CHECKSUM_LEN {
            return Err(BackupError::Damaged);
        }
        if reserved != 0 || !matches!(header.protection, UNPROTECTED | PASSPHRASE) {
            return Err(malformed("an unknown kind of protection"));
        }
        if header.encrypted() {
            if !header.cost.is_allowed() {
                return Err(BackupError::TooCostly);
            }
        } else if !header.is_plain() {
            return Err(malformed("a key's numbers without a key"));
        }
        let content = cursor.take(content_len).ok_or(BackupError::CutShort)?;
        let head = file.get(..HEADER_LEN).ok_or(BackupError::CutShort)?;
        Ok(Whole {
            header,
            head,
            content,
        })
    }
}

/// Checks everything that can be checked without the passphrase.
pub fn peek(file: &[u8]) -> Result<Peek, BackupError> {
    Whole::read(file).map(|w| Peek {
        encrypted: w.header.encrypted(),
    })
}

/// Reads a file. `passphrase` is used only when the file is encrypted.
pub fn open(file: &[u8], passphrase: Option<&str>) -> Result<Contents, BackupError> {
    let whole = Whole::read(file)?;
    if !whole.header.encrypted() {
        return read_body(whole.content);
    }
    let body = crypt::decrypt(
        whole.content,
        whole.head,
        passphrase.ok_or(BackupError::PassphraseNeeded)?,
        whole.header.cost,
        &whole.header.salt,
        &whole.header.nonce,
    )?;
    read_body(&body)
}

/// Makes a file. `entropy`: at least [`crypt::MIN_ENTROPY_LEN`] fresh random bytes from the
/// system.
pub fn seal(
    made: &Made,
    parts: &[Part],
    protection: Protection<'_>,
    entropy: &[u8],
) -> Result<Vec<u8>, BackupError> {
    if let Protection::Passphrase(passphrase) = protection {
        if let Some(problem) = crypt::passphrase_problem(passphrase) {
            return Err(BackupError::WeakPassphrase(problem));
        }
    }
    seal_at_cost(made, parts, protection, Cost::STANDARD, entropy)
}

/// [`seal`] with a cost of the caller's choice and any passphrase: tests make many files, and
/// the standard cost is meant to be slow.
#[doc(hidden)]
pub fn seal_at_cost(
    made: &Made,
    parts: &[Part],
    protection: Protection<'_>,
    cost: Cost,
    entropy: &[u8],
) -> Result<Vec<u8>, BackupError> {
    let body = write_body(made, parts)?;
    let mut header = Header {
        protection: UNPROTECTED,
        cost: Cost {
            memory_kib: 0,
            passes: 0,
            lanes: 0,
        },
        salt: [0; SALT_LEN],
        nonce: [0; NONCE_LEN],
        body_len: u32::try_from(body.len()).map_err(|_| BackupError::TooLarge)?,
    };
    let (head, content) = match protection {
        Protection::None => (header.bytes(), body),
        Protection::Passphrase(passphrase) => {
            let (salt, nonce) = crypt::salt_and_nonce(entropy, &body)?;
            header.protection = PASSPHRASE;
            header.cost = cost;
            header.salt = salt;
            header.nonce = nonce;
            let head = header.bytes();
            let content = crypt::encrypt(&body, &head, passphrase, cost, &salt, &nonce)?;
            (head, content)
        }
    };
    let mut file = head;
    file.extend(content);
    let checksum = Sha256::digest(&file);
    file.extend(checksum);
    Ok(file)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn write_body(made: &Made, parts: &[Part]) -> Result<Vec<u8>, BackupError> {
    let mut entries: Vec<Entry> = Vec::with_capacity(parts.len());
    for part in parts {
        if entries.iter().any(|e| e.kind == part.kind.name()) {
            return Err(malformed("the same part twice"));
        }
        // What is written here can be read again: the same limits on both sides.
        if !scan::fits(&part.json, part.kind.limits()) {
            return Err(BackupError::PartTooLarge { kind: part.kind });
        }
        entries.push(Entry {
            kind: part.kind.name().to_owned(),
            version: part.version,
            bytes: u32::try_from(part.json.len())
                .map_err(|_| BackupError::PartTooLarge { kind: part.kind })?,
            sha256: hex(&Sha256::digest(part.json.as_bytes())),
        });
    }
    let list = serde_json::to_vec(&List {
        made_ms: made.at_ms,
        app: version_text(&made.app),
        parts: entries,
    })
    .map_err(|_| malformed("the list"))?;
    let mut body = u32::try_from(list.len())
        .map_err(|_| BackupError::TooLarge)?
        .to_be_bytes()
        .to_vec();
    body.extend(list);
    for part in parts {
        body.extend(part.json.as_bytes());
    }
    if body.len() > MAX_BODY_BYTES {
        return Err(BackupError::TooLarge);
    }
    Ok(body)
}

/// A version as it is shown ("0.1.0"): letters, digits, `.`, `-` and `+` only, not long.
fn version_text(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        .take(MAX_NAME_CHARS)
        .collect()
}

fn read_body(body: &[u8]) -> Result<Contents, BackupError> {
    let mut cursor = Cursor(body);
    let list = cursor
        .u32()
        .and_then(|n| usize::try_from(n).ok())
        .and_then(|n| cursor.take(n))
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .filter(|text| scan::fits(text, LIST_LIMITS))
        .and_then(|text| serde_json::from_str::<List>(text).ok())
        .ok_or(malformed("no list of what is in it"))?;
    if list.parts.len() > MAX_PARTS {
        return Err(malformed("too many parts"));
    }
    let mut out = Contents {
        made: Made {
            at_ms: list.made_ms,
            app: version_text(&list.app),
        },
        parts: Vec::new(),
        newer: Vec::new(),
        unknown: 0,
    };
    let mut seen: Vec<&str> = Vec::new();
    for entry in &list.parts {
        let bytes = usize::try_from(entry.bytes)
            .ok()
            .and_then(|n| cursor.take(n))
            .ok_or(malformed("a part longer than the file"))?;
        if hex(&Sha256::digest(bytes)) != entry.sha256 {
            return Err(malformed("a part that is not what the list says"));
        }
        if seen.contains(&entry.kind.as_str()) {
            return Err(malformed("the same part twice"));
        }
        seen.push(&entry.kind);
        let Some(kind) = PartKind::from_name(&entry.kind) else {
            out.unknown += 1;
            continue;
        };
        if entry.version == 0 {
            return Err(malformed("a part without a version"));
        }
        if entry.version > kind.version() {
            out.newer.push(kind);
            continue;
        }
        let json = std::str::from_utf8(bytes).map_err(|_| malformed("a part that is no text"))?;
        if !scan::fits(json, kind.limits()) {
            return Err(malformed("a part larger than Jarvis makes it"));
        }
        out.parts.push(Part {
            kind,
            version: entry.version,
            json: json.to_owned(),
        });
    }
    if !cursor.0.is_empty() {
        return Err(malformed("more than the list says"));
    }
    Ok(out)
}
