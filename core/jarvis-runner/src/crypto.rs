//! Key schedule, handshake MACs and the AEAD of data frames (see the crate docs for the
//! exact inputs). Only vetted RustCrypto primitives: HKDF-SHA256, HMAC-SHA256 (verified
//! in constant time), ChaCha20-Poly1305. The labels are part of the protocol; the
//! known-answer tests pin them.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::error::RunnerError;
use crate::{KEY_LEN, MIN_ENTROPY_LEN, PROTOCOL_VERSION};

/// Length of a connection nonce.
pub const NONCE_LEN: usize = 32;
/// Length of the name a client gives each of its keys in its hello.
pub const NAME_LEN: usize = 16;
/// Length of a handshake MAC.
pub const MAC_LEN: usize = 32;
/// Length of the AEAD tag.
pub const TAG_LEN: usize = 16;
/// Protocol magic, in both hellos, the transcript and every AAD.
pub const MAGIC: &[u8; 4] = b"JRUN";

/// Direction byte of client→server frames.
pub const DIR_C2S: u8 = 0x43;
/// Direction byte of server→client frames.
pub const DIR_S2C: u8 = 0x53;
/// Frame kind of data frames (bound into the AAD).
pub const KIND_DATA: u8 = 0x10;

const ENTROPY_SALT: &[u8] = b"jarvis-runner v1 entropy";
const NAME_SALT: &[u8] = b"jarvis-runner v1 name";
const SERVER_FINISHED: &[u8] = b"server-finished";
const CLIENT_FINISHED: &[u8] = b"client-finished";

/// Least number of distinct byte values in the entropy (catches zero or constant fills;
/// 32 random bytes have about 30).
const MIN_DISTINCT_ENTROPY_BYTES: usize = 16;

/// The two kinds of key a side can hold. A key counts only as the kind it is: every use of it
/// carries the kind in its label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// The key both apps keep.
    Lasting,
    /// The key the runner made for one start of Jarvis and handed over in that start's
    /// environment, where others may read it later. It is good for one handshake; the lasting
    /// key comes out of that handshake ([`SessionKeys::next_key`]).
    Launch,
}

impl KeyKind {
    fn session_salt(self) -> &'static [u8] {
        match self {
            KeyKind::Lasting => b"jarvis-runner v1",
            KeyKind::Launch => b"jarvis-runner v1 launch",
        }
    }

    fn label(self) -> &'static [u8] {
        match self {
            KeyKind::Lasting => b"lasting",
            KeyKind::Launch => b"launch",
        }
    }
}

/// A pre-shared key, zeroized on drop, compared in constant time, never printed.
#[derive(Clone)]
pub struct Psk(Zeroizing<[u8; KEY_LEN]>);

impl Psk {
    /// Takes a 32-byte key.
    pub fn new(bytes: &[u8]) -> Result<Self, RunnerError> {
        let array: [u8; KEY_LEN] = bytes.try_into().map_err(|_| RunnerError::Key)?;
        Ok(Self(Zeroizing::new(array)))
    }

    /// The raw bytes, for the shell's secret store only.
    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    /// What a client whose hello has the nonce `nc` calls this key. Another nonce gives another
    /// name, so nobody without the key can tell two hellos of one client from those of two.
    fn name(&self, kind: KeyKind, nc: &[u8; NONCE_LEN]) -> Result<[u8; NAME_LEN], RunnerError> {
        let mut salt = Vec::with_capacity(NAME_SALT.len() + NONCE_LEN);
        salt.extend_from_slice(NAME_SALT);
        salt.extend_from_slice(nc);
        let mut name = [0u8; NAME_LEN];
        Hkdf::<Sha256>::new(Some(&salt), self.0.as_ref())
            .expand(kind.label(), &mut name)
            .map_err(|_| RunnerError::Key)?;
        Ok(name)
    }
}

impl PartialEq for Psk {
    fn eq(&self, other: &Self) -> bool {
        self.0.ct_eq(other.0.as_ref()).into()
    }
}

impl Eq for Psk {}

impl std::fmt::Debug for Psk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Psk(<redacted>)")
    }
}

/// The keys one side holds: at least one, at most one of each kind.
#[derive(Debug, Clone)]
pub struct HeldKeys {
    lasting: Option<Psk>,
    launch: Option<Psk>,
}

impl HeldKeys {
    /// Takes the 32-byte keys a side has. Refuses a side that has none.
    pub fn new(lasting: Option<&[u8]>, launch: Option<&[u8]>) -> Result<Self, RunnerError> {
        if lasting.is_none() && launch.is_none() {
            return Err(RunnerError::Key);
        }
        Ok(Self {
            lasting: lasting.map(Psk::new).transpose()?,
            launch: launch.map(Psk::new).transpose()?,
        })
    }

    /// The keys with their kinds, the lasting one first: where it still fits, nothing has to
    /// change.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (KeyKind, &Psk)> {
        [
            (KeyKind::Lasting, &self.lasting),
            (KeyKind::Launch, &self.launch),
        ]
        .into_iter()
        .filter_map(|(kind, key)| Some((kind, key.as_ref()?)))
    }

    /// The key a client means by `hello`. A client that names none of them gets the first one:
    /// it cannot check the proof, as nobody without the key can.
    pub(crate) fn named_by(&self, hello: &ClientHello) -> Result<(KeyKind, &Psk), RunnerError> {
        for (kind, key) in self.iter() {
            let name = key.name(kind, &hello.nonce)?;
            if bool::from(name.ct_eq(hello.name(kind))) {
                return Ok((kind, key));
            }
        }
        self.iter().next().ok_or(RunnerError::Key)
    }
}

/// What a client says first: its nonce, and a name for each of the two keys it may hold, so that
/// the server knows which one to prove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientHello {
    /// The client's connection nonce.
    pub nonce: [u8; NONCE_LEN],
    /// The name of its lasting key.
    pub lasting: [u8; NAME_LEN],
    /// The name of its launch key.
    pub launch: [u8; NAME_LEN],
}

impl ClientHello {
    /// Its length on the wire.
    pub const LEN: usize = NONCE_LEN + 2 * NAME_LEN;

    /// The hello of a client that holds `keys`. A key it does not have gets a random name, so the
    /// hello does not say which are there.
    pub(crate) fn new(keys: &HeldKeys, entropy: &[u8]) -> Result<Self, RunnerError> {
        let nonce = from_entropy(entropy, b"client-nonce")?;
        let name = |kind: KeyKind, key: &Option<Psk>| match key {
            Some(key) => key.name(kind, &nonce),
            None => from_entropy(entropy, &[b"no key: ", kind.label()].concat()),
        };
        Ok(Self {
            nonce,
            lasting: name(KeyKind::Lasting, &keys.lasting)?,
            launch: name(KeyKind::Launch, &keys.launch)?,
        })
    }

    fn name(&self, kind: KeyKind) -> &[u8; NAME_LEN] {
        match kind {
            KeyKind::Lasting => &self.lasting,
            KeyKind::Launch => &self.launch,
        }
    }

    /// `nonce || lasting || launch`, as on the wire.
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&self.lasting);
        out.extend_from_slice(&self.launch);
    }

    /// Reads what [`ClientHello::write`] wrote; `None` when it has another length.
    pub(crate) fn read(bytes: &[u8]) -> Option<Self> {
        let (nonce, names) = bytes.split_at_checked(NONCE_LEN)?;
        let (lasting, launch) = names.split_at_checked(NAME_LEN)?;
        Some(Self {
            nonce: nonce.try_into().ok()?,
            lasting: lasting.try_into().ok()?,
            launch: launch.try_into().ok()?,
        })
    }
}

/// Refuses entropy that is too short or obviously not random.
pub fn check_entropy(entropy: &[u8]) -> Result<(), RunnerError> {
    if entropy.len() < MIN_ENTROPY_LEN {
        return Err(RunnerError::Entropy);
    }
    let mut seen = [false; 256];
    for b in entropy {
        if let Some(s) = seen.get_mut(usize::from(*b)) {
            *s = true;
        }
    }
    if seen.iter().filter(|s| **s).count() < MIN_DISTINCT_ENTROPY_BYTES {
        return Err(RunnerError::Entropy);
    }
    Ok(())
}

/// Public random bytes of one side (its connection nonce, for example) from shell entropy.
/// `label` separates them, so equal entropy on both sides still gives different nonces.
pub fn from_entropy<const N: usize>(entropy: &[u8], label: &[u8]) -> Result<[u8; N], RunnerError> {
    check_entropy(entropy)?;
    let mut out = [0u8; N];
    Hkdf::<Sha256>::new(Some(ENTROPY_SALT), entropy)
        .expand(label, &mut out)
        .map_err(|_| RunnerError::Entropy)?;
    Ok(out)
}

/// The keys of one connection. Zeroized on drop.
pub struct SessionKeys {
    mac: Zeroizing<[u8; 32]>,
    c2s: Zeroizing<[u8; 32]>,
    s2c: Zeroizing<[u8; 32]>,
    next: Option<Psk>,
    transcript: Vec<u8>,
}

impl std::fmt::Debug for SessionKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionKeys(<redacted>)")
    }
}

impl SessionKeys {
    /// Derives the keys of the connection that `hello` began and the server answered with the
    /// nonce `ns`, from `psk`, a key of the kind `kind`.
    pub fn derive(
        kind: KeyKind,
        psk: &Psk,
        hello: &ClientHello,
        ns: &[u8; NONCE_LEN],
    ) -> Result<Self, RunnerError> {
        let mut salt = Vec::with_capacity(kind.session_salt().len() + 2 * NONCE_LEN);
        salt.extend_from_slice(kind.session_salt());
        salt.extend_from_slice(&hello.nonce);
        salt.extend_from_slice(ns);
        let hk = Hkdf::<Sha256>::new(Some(&salt), psk.0.as_ref());
        let expand = |info: &[u8]| -> Result<Zeroizing<[u8; 32]>, RunnerError> {
            let mut out = Zeroizing::new([0u8; 32]);
            hk.expand(info, out.as_mut())
                .map_err(|_| RunnerError::Auth)?;
            Ok(out)
        };
        let mut transcript = Vec::with_capacity(MAGIC.len() + 1 + ClientHello::LEN + NONCE_LEN);
        transcript.extend_from_slice(MAGIC);
        transcript.push(PROTOCOL_VERSION);
        hello.write(&mut transcript);
        transcript.extend_from_slice(ns);
        Ok(Self {
            mac: expand(b"mac")?,
            c2s: expand(b"client-to-server")?,
            s2c: expand(b"server-to-client")?,
            next: match kind {
                KeyKind::Lasting => None,
                KeyKind::Launch => Some(Psk(expand(b"lasting-key")?)),
            },
            transcript,
        })
    }

    /// The lasting key both sides keep from now on, when this connection was made with a launch
    /// key. It depends on both nonces: the launch key alone does not give it.
    pub fn next_key(&self) -> Option<&Psk> {
        self.next.as_ref()
    }

    fn hmac(&self, label: &[u8]) -> Result<Hmac<Sha256>, RunnerError> {
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(self.mac.as_ref())
            .map_err(|_| RunnerError::Auth)?;
        mac.update(label);
        mac.update(&self.transcript);
        Ok(mac)
    }

    /// The server's proof of the key.
    pub fn server_mac(&self) -> Result<[u8; MAC_LEN], RunnerError> {
        Ok(self.hmac(SERVER_FINISHED)?.finalize().into_bytes().into())
    }

    /// The client's proof of the key.
    pub fn client_mac(&self) -> Result<[u8; MAC_LEN], RunnerError> {
        Ok(self.hmac(CLIENT_FINISHED)?.finalize().into_bytes().into())
    }

    /// Checks the server's proof (constant time).
    pub fn verify_server(&self, tag: &[u8]) -> Result<(), RunnerError> {
        self.hmac(SERVER_FINISHED)?
            .verify_slice(tag)
            .map_err(|_| RunnerError::Auth)
    }

    /// Checks the client's proof (constant time).
    pub fn verify_client(&self, tag: &[u8]) -> Result<(), RunnerError> {
        self.hmac(CLIENT_FINISHED)?
            .verify_slice(tag)
            .map_err(|_| RunnerError::Auth)
    }

    fn key(&self, direction: u8) -> &[u8; 32] {
        if direction == DIR_C2S {
            &self.c2s
        } else {
            &self.s2c
        }
    }

    /// Seals `plaintext` as data frame `counter` in `direction`; returns ciphertext || tag.
    pub fn seal(
        &self,
        direction: u8,
        counter: u64,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, RunnerError> {
        let cipher =
            ChaCha20Poly1305::new_from_slice(self.key(direction)).map_err(|_| RunnerError::Auth)?;
        let aad = aad(counter);
        cipher
            .encrypt(
                &nonce(direction, counter),
                Payload {
                    msg: plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| RunnerError::Auth)
    }

    /// Opens data frame `counter` in `direction`. Any failure is [`RunnerError::Auth`].
    pub fn open(&self, direction: u8, counter: u64, sealed: &[u8]) -> Result<Vec<u8>, RunnerError> {
        if sealed.len() < TAG_LEN {
            return Err(RunnerError::Auth);
        }
        let cipher =
            ChaCha20Poly1305::new_from_slice(self.key(direction)).map_err(|_| RunnerError::Auth)?;
        let aad = aad(counter);
        cipher
            .decrypt(
                &nonce(direction, counter),
                Payload {
                    msg: sealed,
                    aad: &aad,
                },
            )
            .map_err(|_| RunnerError::Auth)
    }
}

fn nonce(direction: u8, counter: u64) -> Nonce {
    let mut n = [0u8; 12];
    let parts = [direction, 0, 0, 0]
        .into_iter()
        .chain(counter.to_be_bytes());
    for (dst, src) in n.iter_mut().zip(parts) {
        *dst = src;
    }
    Nonce::from(n)
}

fn aad(counter: u64) -> [u8; 14] {
    let mut a = [0u8; 14];
    let parts = MAGIC
        .iter()
        .copied()
        .chain([PROTOCOL_VERSION, KIND_DATA])
        .chain(counter.to_be_bytes());
    for (dst, src) in a.iter_mut().zip(parts) {
        *dst = src;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// Pins the labels and input order: changing any breaks every runner build in the
    /// field, so it must be a deliberate version bump.
    #[test]
    fn known_answer() {
        // Recomputed from the same inputs every run, and compared with the values pinned
        // when the protocol was written.
        for (kind, pinned) in KNOWN_ANSWERS {
            let psk = Psk::new(&[7u8; 32]).unwrap();
            let name = psk.name(kind, &HELLO.nonce).unwrap();
            let keys = SessionKeys::derive(kind, &psk, &HELLO, &[2u8; 32]).unwrap();
            let s = keys.server_mac().unwrap();
            let c = keys.client_mac().unwrap();
            let sealed = keys.seal(DIR_C2S, 0, b"hi").unwrap();
            let next = keys.next_key().map(|k| hex(k.as_bytes()));
            let next = next.unwrap_or_else(|| "none".into());
            assert_eq!(
                [hex(&name), hex(&s), hex(&c), hex(&sealed), next],
                pinned,
                "the runner protocol's key schedule changed ({kind:?})"
            );
        }
    }

    const HELLO: ClientHello = ClientHello {
        nonce: [1; 32],
        lasting: [5; 16],
        launch: [6; 16],
    };

    // Name, server's proof, client's proof, a sealed frame, the new lasting key. Pinned again for
    // protocol version 5: the version is part of the proofs and of every frame, the formulas are
    // those of version 4. Computed by a second program from the formulas in the crate docs, not
    // copied from this one; it gives the values that were pinned for version 4 too.
    const KNOWN_ANSWERS: [(KeyKind, [&str; 5]); 2] = [
        (
            KeyKind::Lasting,
            [
                "3671cee15b5a5c6df126591cc42897e8",
                "ce51df9500e5f200c0587b5b7a71362098d20a2882b8fb06e4d730e893954a2a",
                "fd92f47d56f422bde5d7f6e10cfbf66af8501d3f3de069ef3713740d97d613d5",
                "b3dde0eae325229bb28a657a7b677f10daf4",
                "none",
            ],
        ),
        (
            KeyKind::Launch,
            [
                "237c4206ae8be10058d3f15f3208d44a",
                "e18062286b44c5c55d032c6ebc95e6b17f1f9c1d6bfeb4c6833834a774b9b397",
                "25cefe437eaf2a28f0e220a7dad7cb5c964347fcd7ae374088ea3a63d5a99e86",
                "77bf7a13e93a0e3f377fcf57253dc7a6325c",
                "073d79bbad65d30ce9c50b415a06754faf2277c49205ce53f8b86052f4ef185e",
            ],
        ),
    ];

    #[test]
    fn directions_and_counters_separate_frames() {
        let psk = Psk::new(&[9u8; 32]).unwrap();
        let keys = SessionKeys::derive(KeyKind::Lasting, &psk, &HELLO, &[4u8; 32]).unwrap();
        let sealed = keys.seal(DIR_C2S, 5, b"payload").unwrap();
        assert_eq!(keys.open(DIR_C2S, 5, &sealed).unwrap(), b"payload");
        assert_eq!(keys.open(DIR_S2C, 5, &sealed), Err(RunnerError::Auth));
        assert_eq!(keys.open(DIR_C2S, 6, &sealed), Err(RunnerError::Auth));
        assert_eq!(keys.open(DIR_C2S, 5, &sealed[..3]), Err(RunnerError::Auth));
    }

    #[test]
    fn entropy_is_checked() {
        assert_eq!(check_entropy(&[0u8; 64]), Err(RunnerError::Entropy));
        assert_eq!(check_entropy(&[1u8; 8]), Err(RunnerError::Entropy));
        let good: Vec<u8> = (0u8..32).map(|i| i.wrapping_mul(37)).collect();
        assert!(check_entropy(&good).is_ok());
    }
}
