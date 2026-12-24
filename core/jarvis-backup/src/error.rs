//! Why a backup file is not opened, or was not made.

use crate::part::PartKind;

/// Every way opening or making a backup file can fail. No error repeats anything the file
/// says: whoever made it does not get to write what the owner reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BackupError {
    /// The file does not start like a backup.
    #[error("not a Jarvis backup")]
    NotABackup,
    /// Longer than any backup ([`crate::MAX_FILE_BYTES`]). Nothing in it was read.
    #[error("larger than a backup can be")]
    TooLarge,
    /// Shorter than it says it is: a copy or a download that did not finish.
    #[error("the file is cut short")]
    CutShort,
    /// Its checksum does not match what is in it.
    #[error("the file is damaged")]
    Damaged,
    /// Whole, and written in a format this version does not know.
    #[error("made by a newer version of Jarvis (format {found})")]
    NewerFormat {
        /// The format's number.
        found: u16,
    },
    /// The file is encrypted and no passphrase was given.
    #[error("the file needs its passphrase")]
    PassphraseNeeded,
    /// The passphrase does not open it. The file is whole (its checksum matched), so either
    /// the passphrase is another one or somebody changed the file on purpose.
    #[error("the passphrase does not open this file")]
    WrongPassphrase,
    /// Turning the passphrase into the key would take more memory or time than any file made
    /// by Jarvis asks for. Nothing was tried.
    #[error("opening the file would cost more than a backup may ask for")]
    TooCostly,
    /// The checksums match and the content still makes no sense: not written by Jarvis.
    #[error("not made by Jarvis: {what}")]
    Malformed {
        /// Which rule it breaks.
        what: &'static str,
    },
    /// Making a file: the passphrase is too easy to guess.
    #[error("the passphrase is too weak: {0:?}")]
    WeakPassphrase(PassphraseProblem),
    /// Making a file: this part is larger than a file may hold.
    #[error("too much to fit into a backup: {}", kind.name())]
    PartTooLarge {
        /// Which part.
        kind: PartKind,
    },
    /// Making a file: the random bytes are too few or not random.
    #[error("the random bytes were refused")]
    Entropy,
    /// One of the phone's own stores could not be read. The file is not the problem.
    #[error("the phone's own {} could not be read", kind.name())]
    Phone {
        /// Which store.
        kind: PartKind,
    },
}

/// What is wrong with a passphrase the owner chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassphraseProblem {
    /// Fewer than [`crate::MIN_PASSPHRASE_CHARS`] characters.
    TooShort,
    /// Only digits: a code is guessed from a list of all codes.
    OnlyDigits,
    /// The same few characters over and over.
    Repetitive,
}
