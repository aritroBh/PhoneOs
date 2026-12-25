//! What only the owner can do: the parts of a sign-in, a purchase or an identity check that
//! Jarvis recognises, never touches and waits for.
//!
//! Jarvis goes as far as iOS's own suggestion for a saved password, passkey or code. What
//! comes after it — a look into the camera, a passcode, a sheet that buys or saves something —
//! is the owner's. The session then waits ([`crate::Effect::AwaitOwner`]) like it waits for an
//! unlock: no step, no model call, a look from time to time, and it goes on by itself.

use serde::{Deserialize, Serialize};

/// What the session waits for the owner to do. The words shown for it are fixed
/// ([`OwnerNeed::sentence`]): no text of a page, a sheet or an account is ever part of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerNeed {
    /// The phone's own check of who holds it: Face ID, Touch ID or the passcode.
    Identity,
    /// The system's passkey sheet.
    Passkey,
    /// A choice between several saved accounts that the task does not name one of, or the
    /// system's list of saved passwords.
    Account,
    /// A password only the owner can enter: iOS offers no saved one for this place.
    Password,
    /// A one-time code only the owner can enter: iOS offers none.
    Code,
    /// A new password, or the system's suggestion of a strong one.
    NewPassword,
    /// The system's question whether to save or change a saved password.
    SavePassword,
    /// The Apple Account's sheet (Sign in with Apple, the account's password).
    AppleAccount,
    /// An App Store purchase, a subscription, or restoring one.
    Purchase,
    /// Apple Pay.
    ApplePay,
    /// A test that a person is there.
    Captcha,
    /// A system sheet of a process that belongs to this list, of which Jarvis cannot tell what
    /// it asks.
    SystemSheet,
}

impl OwnerNeed {
    /// Every need, in declaration order.
    pub const ALL: [OwnerNeed; 12] = [
        OwnerNeed::Identity,
        OwnerNeed::Passkey,
        OwnerNeed::Account,
        OwnerNeed::Password,
        OwnerNeed::Code,
        OwnerNeed::NewPassword,
        OwnerNeed::SavePassword,
        OwnerNeed::AppleAccount,
        OwnerNeed::Purchase,
        OwnerNeed::ApplePay,
        OwnerNeed::Captcha,
        OwnerNeed::SystemSheet,
    ];

    /// The name on the wire and in JSON (`"identity"`, `"save_password"`).
    pub fn name(self) -> &'static str {
        match self {
            OwnerNeed::Identity => "identity",
            OwnerNeed::Passkey => "passkey",
            OwnerNeed::Account => "account",
            OwnerNeed::Password => "password",
            OwnerNeed::Code => "code",
            OwnerNeed::NewPassword => "new_password",
            OwnerNeed::SavePassword => "save_password",
            OwnerNeed::AppleAccount => "apple_account",
            OwnerNeed::Purchase => "purchase",
            OwnerNeed::ApplePay => "apple_pay",
            OwnerNeed::Captcha => "captcha",
            OwnerNeed::SystemSheet => "system_sheet",
        }
    }

    /// What is needed, for a list or a history line ("Face ID or the passcode").
    pub fn what(self) -> &'static str {
        match self {
            OwnerNeed::Identity => "Face ID or the passcode",
            OwnerNeed::Passkey => "the passkey",
            OwnerNeed::Account => "the choice of an account",
            OwnerNeed::Password => "the password",
            OwnerNeed::Code => "the code",
            OwnerNeed::NewPassword => "a new password",
            OwnerNeed::SavePassword => "the question about saving a password",
            OwnerNeed::AppleAccount => "the Apple Account sheet",
            OwnerNeed::Purchase => "the purchase sheet",
            OwnerNeed::ApplePay => "Apple Pay",
            OwnerNeed::Captcha => "the check that you are a person",
            OwnerNeed::SystemSheet => "a sheet of the phone's own",
        }
    }

    /// What the owner is told, in fixed words: `place` is the app or site as the phone names
    /// it (`None` when it is not known, or not to be shown).
    pub fn sentence(self, place: Option<&str>) -> String {
        let here = place
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map_or_else(String::new, |p| format!(" in {p}"));
        match self {
            OwnerNeed::Identity => format!("Face ID or your passcode is needed{here}."),
            OwnerNeed::Passkey => format!("Your passkey is needed{here}."),
            OwnerNeed::Account => format!("Please choose the account{here}."),
            OwnerNeed::Password => format!("Please enter the password{here}."),
            OwnerNeed::Code => format!("Please enter the code{here}."),
            OwnerNeed::NewPassword => format!("Please set the new password{here}."),
            OwnerNeed::SavePassword => {
                format!("Please decide{here} whether the password is saved.")
            }
            OwnerNeed::AppleAccount => format!("Your Apple Account is needed{here}."),
            OwnerNeed::Purchase => format!("A purchase{here} waits for you."),
            OwnerNeed::ApplePay => format!("Apple Pay{here} waits for you."),
            OwnerNeed::Captcha => format!("Please show{here} that you are a person."),
            OwnerNeed::SystemSheet => format!("The phone asks you something{here}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_need_is_listed_once_and_named_as_its_json() {
        let mut names: Vec<&str> = OwnerNeed::ALL.iter().map(|n| n.name()).collect();
        for n in OwnerNeed::ALL {
            assert_eq!(
                serde_json::to_value(n).unwrap(),
                serde_json::Value::from(n.name())
            );
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), OwnerNeed::ALL.len());
    }

    #[test]
    fn the_sentence_names_the_place_only_when_given_one() {
        for n in OwnerNeed::ALL {
            let named = n.sentence(Some("Acme"));
            assert!(named.contains(" in Acme"), "{named}");
            for none in [None, Some(""), Some("  ")] {
                let bare = n.sentence(none);
                assert!(!bare.contains(" in "), "{bare}");
                assert!(bare.ends_with('.'), "{bare}");
            }
        }
        assert_eq!(
            OwnerNeed::Identity.sentence(Some("Acme")),
            "Face ID or your passcode is needed in Acme."
        );
    }
}
