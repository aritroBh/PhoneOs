//! From the owner's passphrase to an encrypted file and back.
//!
//! Nothing here is a cipher of its own. The passphrase becomes a key with Argon2id (RFC 9106,
//! crate `argon2`), which is slow and needs much memory on purpose: whoever tries passphrases
//! on a copied file pays that price for every guess. The key encrypts the file with
//! ChaCha20-Poly1305 (RFC 8439, crate `chacha20poly1305`), which also notices every change to
//! the content and to the file's first bytes. A passphrase is used for one call and is
//! overwritten in memory by its owner; it is in no file, no log and no error.

use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::error::{BackupError, PassphraseProblem};

/// Length of the salt, in bytes (what RFC 9106 recommends).
pub(crate) const SALT_LEN: usize = 16;
/// Length of the cipher's nonce, in bytes.
pub(crate) const NONCE_LEN: usize = 12;
/// How much longer the encrypted content is than the plain one: the cipher's tag.
pub(crate) const TAG_LEN: usize = 16;
/// Least random bytes the shell passes to make a file.
pub const MIN_ENTROPY_LEN: usize = 32;
/// Fewest characters of a passphrase. Ten small letters picked at random are 47 bits. One
/// guess took 0.26 s and 64 MiB on one 2.1 GHz server core (not measured on an iPhone); at ten
/// guesses a second, trying half of them takes 200,000 years, and of eight letters 300.
pub const MIN_PASSPHRASE_CHARS: usize = 10;

/// What one key costs: Argon2id's memory, passes over it, and lanes. Stored in the file, so a
/// later version may ask for more and older files still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    /// Memory in KiB.
    pub memory_kib: u32,
    /// Passes over the memory.
    pub passes: u32,
    /// Lanes (computed one after the other here).
    pub lanes: u32,
}

impl Cost {
    /// What this build writes: 64 MiB and 3 passes, the second recommended choice of RFC 9106
    /// (for less memory than a server has), with one lane because one processor does the work.
    pub const STANDARD: Cost = Cost {
        memory_kib: 64 * 1024,
        passes: 3,
        lanes: 1,
    };

    /// Most memory a file may ask for: twice the standard, so that a later version can ask for
    /// more and a hostile file cannot ask for all the phone has.
    const MAX_MEMORY_KIB: u32 = 128 * 1024;
    /// Most work a file may ask for, as memory times passes: about five times the standard, so
    /// a hostile file cannot keep the phone busy for minutes.
    const MAX_WORK_KIB: u64 = 1024 * 1024;
    /// Most lanes a file may ask for (RFC 9106 recommends 4). Checked before the crate sees
    /// the number: it multiplies it without a check of its own.
    const MAX_LANES: u32 = 4;

    /// The cost as Argon2 takes it; `None` when it is over the limits above or no valid cost.
    fn params(self) -> Option<Params> {
        let work = u64::from(self.memory_kib) * u64::from(self.passes);
        if self.memory_kib > Self::MAX_MEMORY_KIB
            || work > Self::MAX_WORK_KIB
            || self.lanes > Self::MAX_LANES
        {
            return None;
        }
        Params::new(self.memory_kib, self.passes, self.lanes, Some(KEY_LEN)).ok()
    }

    /// Whether a file asking for this is opened at all.
    pub(crate) fn is_allowed(self) -> bool {
        self.params().is_some()
    }
}

const KEY_LEN: usize = 32;

/// What is wrong with `passphrase` for a new file; `None` when it may be used. Never asked
/// when a file is opened: there only the right one matters.
pub fn passphrase_problem(passphrase: &str) -> Option<PassphraseProblem> {
    let chars: Vec<char> = passphrase.chars().collect();
    if chars.len() < MIN_PASSPHRASE_CHARS {
        return Some(PassphraseProblem::TooShort);
    }
    if chars.iter().all(|c| c.is_numeric() || c.is_whitespace()) {
        return Some(PassphraseProblem::OnlyDigits);
    }
    let mut distinct = chars;
    distinct.sort_unstable();
    distinct.dedup();
    if distinct.len() < 5 {
        return Some(PassphraseProblem::Repetitive);
    }
    None
}

/// The salt and the nonce of a new file. They are made from the shell's random bytes and from
/// what is encrypted, so even random bytes that were used before (a broken generator) never
/// give two different files the same key and nonce.
pub(crate) fn salt_and_nonce(
    entropy: &[u8],
    body: &[u8],
) -> Result<([u8; SALT_LEN], [u8; NONCE_LEN]), BackupError> {
    let distinct: std::collections::BTreeSet<u8> = entropy.iter().copied().collect();
    // 32 random bytes have about 30 different values; an empty or constant buffer has one.
    if entropy.len() < MIN_ENTROPY_LEN || distinct.len() < MIN_ENTROPY_LEN / 2 {
        return Err(BackupError::Entropy);
    }
    let body_hash = Sha256::digest(body);
    let derive = |label: &[u8]| -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(label);
        h.update(Sha256::digest(entropy));
        h.update(body_hash);
        h.finalize().into()
    };
    let salt = first(&derive(b"jarvis-backup salt")).ok_or(BackupError::Entropy)?;
    let nonce = first(&derive(b"jarvis-backup nonce")).ok_or(BackupError::Entropy)?;
    Ok((salt, nonce))
}

/// The first `N` bytes.
fn first<const N: usize>(bytes: &[u8]) -> Option<[u8; N]> {
    bytes.get(..N)?.try_into().ok()
}

fn cipher(
    passphrase: &str,
    salt: &[u8; SALT_LEN],
    cost: Cost,
) -> Result<ChaCha20Poly1305, BackupError> {
    let params = cost.params().ok_or(BackupError::TooCostly)?;
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    derive_key(passphrase.as_bytes(), salt, params, key.as_mut_slice())
        .map_err(|_| BackupError::TooCostly)?;
    Ok(ChaCha20Poly1305::new(Key::from_slice(key.as_slice())))
}

/// Argon2id. The memory it works in is taken here: the crate's own call for that brings a
/// format for password files with it that nothing here needs.
fn derive_key(
    passphrase: &[u8],
    salt: &[u8],
    params: Params,
    key: &mut [u8],
) -> Result<(), argon2::Error> {
    let mut memory = vec![Block::default(); params.block_count()];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into_with_memory(
        passphrase,
        salt,
        key,
        &mut memory,
    )
}

/// Encrypts `body`. `header` stays readable and is protected against changes too.
pub(crate) fn encrypt(
    body: &[u8],
    header: &[u8],
    passphrase: &str,
    cost: Cost,
    salt: &[u8; SALT_LEN],
    nonce: &[u8; NONCE_LEN],
) -> Result<Vec<u8>, BackupError> {
    cipher(passphrase, salt, cost)?
        .encrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: body,
                aad: header,
            },
        )
        // Only for more than 256 GiB.
        .map_err(|_| BackupError::TooLarge)
}

/// The content of an encrypted file, when the passphrase is the one it was made with and
/// neither the content nor `header` was changed.
pub(crate) fn decrypt(
    encrypted: &[u8],
    header: &[u8],
    passphrase: &str,
    cost: Cost,
    salt: &[u8; SALT_LEN],
    nonce: &[u8; NONCE_LEN],
) -> Result<Vec<u8>, BackupError> {
    cipher(passphrase, salt, cost)?
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: encrypted,
                aad: header,
            },
        )
        .map_err(|_| BackupError::WrongPassphrase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cost_a_file_may_ask_for_is_bounded() {
        let cost = |memory_kib, passes, lanes| Cost {
            memory_kib,
            passes,
            lanes,
        };
        assert!(Cost::STANDARD.is_allowed());
        assert!(cost(128 * 1024, 8, 4).is_allowed());
        assert!(cost(8, 1, 1).is_allowed(), "the least Argon2 takes");
        for (what, c) in [
            ("4 TiB", cost(u32::MAX, 1, 1)),
            ("a little over the memory limit", cost(128 * 1024 + 1, 1, 1)),
            ("endless passes", cost(8, u32::MAX, 1)),
            ("too much work", cost(128 * 1024, 9, 1)),
            ("no memory", cost(0, 3, 1)),
            ("no passes", cost(64 * 1024, 0, 1)),
            ("no lanes", cost(64 * 1024, 3, 0)),
            ("endless lanes", cost(64 * 1024, 3, u32::MAX)),
        ] {
            assert!(!c.is_allowed(), "{what}");
        }
    }

    /// RFC 9106, section 5.3, needs a secret and associated data; this is the reference
    /// implementation's own test vector for Argon2id, version 0x13, t = 2, m = 2^8 KiB, p = 1.
    #[test]
    fn argon2id_is_the_published_function() {
        let mut out = [0u8; 32];
        let params = Params::new(256, 2, 1, Some(32)).unwrap();
        derive_key(b"password", b"somesalt", params, &mut out).unwrap();
        let hex: String = out.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "9dfeb910e80bad0311fee20f9c0e2b12c17987b4cac90c2ef54d5b3021c68bfe"
        );
    }

    #[test]
    fn weak_passphrases_are_named() {
        use PassphraseProblem::*;
        for (p, problem) in [
            ("", TooShort),
            ("pässwörtl", TooShort),
            ("1234567890", OnlyDigits),
            ("2026 12 24 18 30", OnlyDigits),
            ("aaaaaaaaaaaa", Repetitive),
            ("ababababcdcd", Repetitive),
            ("abcdefghi", TooShort),
        ] {
            assert_eq!(passphrase_problem(p), Some(problem), "{p:?}");
        }
        for p in [
            // Ten characters, five different ones: just enough of both.
            "abcdeabcde",
            "four plain words here",
            "пароль-на-весь",
            "密碼密碼一二三四五六七",
        ] {
            assert_eq!(passphrase_problem(p), None, "{p:?}");
        }
    }

    #[test]
    fn salt_and_nonce_follow_the_random_bytes_and_the_content() {
        let random: Vec<u8> = (0u8..32).map(|i| i.wrapping_mul(37)).collect();
        let a = salt_and_nonce(&random, b"one").unwrap();
        assert_eq!(a, salt_and_nonce(&random, b"one").unwrap());
        let b = salt_and_nonce(&random, b"two").unwrap();
        assert!(
            a.0 != b.0 && a.1 != b.1,
            "the same random bytes, another content"
        );
        for bad in [&[][..], &[7u8; 64][..], random.get(..31).unwrap()] {
            assert_eq!(salt_and_nonce(bad, b"one"), Err(BackupError::Entropy));
        }
    }
}
