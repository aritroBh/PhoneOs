//! How a paired device finds its phone again on the network.
//!
//! The phone announces its listener over Bonjour. Its address, its port and its name can
//! all have changed since the pairing, so none of them says which of the phones found is
//! the paired one. The announcement therefore carries a *mark*: text that a device paired
//! with this phone recognises and that tells nobody else anything.
//!
//! ```text
//! mark   = base64( 0x01 || salt (16) || tag × MAX_DEVICES (8 each, sorted) )
//! tag    = HMAC(find_key, lp("phone-here", salt))[..8]          one per paired device
//! filler = HKDF(ENT, entropy).expand(lp("announce-filler", i), 8)   in the places left
//! ```
//!
//! What a stranger on the network learns from it: nothing. Without a device key a tag
//! cannot be told from random bytes; the places left over are filled, so the number of
//! paired devices does not show; and the shell asks for a new mark (a new salt) whenever
//! the listener starts and whenever the paired devices change, so two marks of one phone
//! cannot be linked.
//!
//! What it does not prove: that the one announcing it is the phone. A mark can be copied.
//! The connect handshake proves the phone, as it does for a typed address; a device that
//! follows a copied mark shows the stranger its device id (random, and sent in clear with
//! every connect) and nothing else. A device dials only what carries its mark, so it does
//! not show that id to every host that says it runs Jarvis.

use crate::client::ClientCredentials;
use crate::crypto::{announce_filler, announce_salt, announce_tag, check_entropy, Secret32};
use crate::error::HubError;
use crate::store::MAX_DEVICES;
use crate::viewer::{base64_decode, base64_encode};

/// Length of a mark's salt, in bytes.
pub const MARK_SALT_LEN: usize = 16;
/// Length of one device's tag, in bytes. A mark is compared with one key only, and holds
/// [`MAX_DEVICES`] tags: a stranger's phone is taken for the paired one with probability
/// 2^-61.
pub const MARK_TAG_LEN: usize = 8;
/// First byte of a mark; one that begins otherwise comes from a newer phone and is not
/// recognised.
const MARK_VERSION: u8 = 1;
/// Length of a mark before base64, in bytes.
const MARK_LEN: usize = 1 + MARK_SALT_LEN + MAX_DEVICES * MARK_TAG_LEN;

/// A new mark for a phone paired with the devices that hold `keys` (at most
/// [`MAX_DEVICES`]). `entropy` as for every entry point: at least 32 fresh CSPRNG bytes.
pub(crate) fn mark<'a>(
    keys: impl Iterator<Item = &'a Secret32>,
    entropy: &[u8],
) -> Result<String, HubError> {
    check_entropy(entropy)?;
    let salt = announce_salt(entropy).map_err(|_| HubError::Crypto)?;
    let mut tags = Vec::with_capacity(MAX_DEVICES);
    for key in keys.take(MAX_DEVICES) {
        tags.push(announce_tag(key, &salt).map_err(|_| HubError::Crypto)?);
    }
    for i in tags.len()..MAX_DEVICES {
        tags.push(announce_filler(entropy, i).map_err(|_| HubError::Crypto)?);
    }
    // In no order that says which places are taken.
    tags.sort_unstable();
    let mut out = Vec::with_capacity(MARK_LEN);
    out.push(MARK_VERSION);
    out.extend_from_slice(&salt);
    for tag in &tags {
        out.extend_from_slice(tag);
    }
    Ok(base64_encode(&out))
}

impl ClientCredentials {
    /// Whether `mark`, from a phone's announcement, is that of the phone these credentials
    /// are for. Anything that is not a mark is not. The announcement proves nothing (see
    /// the module docs of `announce`): it only says which phone to dial.
    pub fn recognises(&self, mark: &str) -> bool {
        let Some(bytes) = base64_decode(mark).filter(|b| b.len() == MARK_LEN) else {
            return false;
        };
        let Some((&version, rest)) = bytes.split_first() else {
            return false;
        };
        let Some((salt, tags)) = rest.split_first_chunk::<MARK_SALT_LEN>() else {
            return false;
        };
        if version != MARK_VERSION {
            return false;
        }
        announce_tag(&self.device_key, salt)
            .is_ok_and(|own| tags.as_chunks::<MARK_TAG_LEN>().0.contains(&own))
    }
}
