#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The file itself: what comes out is what went in, and nothing comes out of a file that was
//! cut, changed, made by a newer Jarvis or made to do harm.

mod common;
use common::*;

use jarvis_backup::{
    open, peek, seal, BackupError, Contents, Part, PartKind, PassphraseProblem, Peek, Protection,
    MAX_FILE_BYTES,
};

/// Every kind of part with random JSON text in it.
fn random_parts(rng: &mut Rng) -> Vec<Part> {
    PartKind::ALL
        .into_iter()
        .filter(|_| !rng.chance(4))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|kind| {
            let items: Vec<String> = (0..rng.below(20)).map(|_| rng.text(200)).collect();
            Part::new(kind, serde_json::json!({ "items": items }).to_string())
        })
        .collect()
}

#[test]
fn what_went_in_comes_out() {
    let mut rng = Rng::new(1);
    for round in 0..200 {
        let parts = random_parts(&mut rng);
        let same = Contents {
            made: made(),
            parts: parts.clone(),
            newer: Vec::new(),
            unknown: 0,
        };
        let file = encrypted(&parts, round);
        assert_eq!(peek(&file), Ok(Peek { encrypted: true }));
        assert_eq!(open(&file, Some(PASSPHRASE)), Ok(same.clone()));
        let file = plain(&parts);
        assert_eq!(peek(&file), Ok(Peek { encrypted: false }));
        assert_eq!(open(&file, None), Ok(same.clone()));
        // A passphrase that is not needed does no harm.
        assert_eq!(open(&file, Some("whatever")), Ok(same));
    }
}

#[test]
fn a_new_file_has_the_standard_cost_and_opens_again() {
    let parts = [Part::new(PartKind::Settings, "{}".to_owned())];
    let file = seal(
        &made(),
        &parts,
        Protection::Passphrase(PASSPHRASE),
        &entropy(1),
    )
    .unwrap();
    // 64 MiB, 3 passes, 1 lane, as the documents say. A cheaper key would open the file just
    // as well, and only whoever guesses passphrases would notice.
    assert_eq!(file[12..24], [0, 1, 0, 0, 0, 0, 0, 3, 0, 0, 0, 1]);
    assert_eq!(open(&file, Some(PASSPHRASE)).unwrap().parts, parts);
}

#[test]
fn only_the_right_passphrase_opens_it() {
    let file = encrypted(&[Part::new(PartKind::Settings, "{}".to_owned())], 1);
    assert_eq!(open(&file, None), Err(BackupError::PassphraseNeeded));
    for wrong in [
        "",
        "four plain words her",
        "four plain words here ",
        "Four plain words here",
    ] {
        assert_eq!(
            open(&file, Some(wrong)),
            Err(BackupError::WrongPassphrase),
            "{wrong:?}"
        );
    }
}

#[test]
fn the_same_content_and_passphrase_never_make_the_same_file_twice() {
    let parts = [Part::new(PartKind::Settings, "{}".to_owned())];
    let (a, b) = (encrypted(&parts, 1), encrypted(&parts, 2));
    // Salt and nonce, and so everything behind them.
    assert_ne!(a[24..52], b[24..52]);
    assert_ne!(a[56..], b[56..]);
}

#[test]
fn an_encrypted_file_shows_nothing_of_the_owner() {
    let secret = "water the garden at seven";
    let json = serde_json::json!({ "name": secret }).to_string();
    let parts = [Part::new(PartKind::Settings, json)];
    let holds = |file: &[u8], text: &str| file.windows(text.len()).any(|w| w == text.as_bytes());
    let file = encrypted(&parts, 1);
    for text in [secret, "settings", "made_ms", PASSPHRASE] {
        assert!(!holds(&file, text), "{text}");
    }
    assert!(holds(&plain(&parts), secret));
}

#[test]
fn a_weak_passphrase_makes_no_file() {
    for (p, problem) in [
        ("short", PassphraseProblem::TooShort),
        ("0123456789", PassphraseProblem::OnlyDigits),
    ] {
        assert_eq!(
            seal(&made(), &[], Protection::Passphrase(p), &entropy(1)),
            Err(BackupError::WeakPassphrase(problem))
        );
    }
    // Random bytes: 32 of them, with at least 16 different ones. (Real ones have about 30.)
    let bytes = |count: u8, different: u8| (0..count).map(|i| i % different).collect::<Vec<u8>>();
    for (entropy, usable) in [
        (vec![0; 32], false),
        (bytes(31, 31), false),
        (bytes(32, 15), false),
        (bytes(32, 16), true),
        (bytes(32, 32), true),
    ] {
        let file = seal(&made(), &[], Protection::Passphrase(PASSPHRASE), &entropy);
        assert_eq!(
            file.err(),
            (!usable).then_some(BackupError::Entropy),
            "{entropy:?}"
        );
    }
}

// ---- cut and changed -----------------------------------------------------------------------

#[test]
fn a_file_cut_anywhere_is_told_from_a_foreign_one() {
    let parts = [Part::new(PartKind::Settings, r#"{"a":1}"#.to_owned())];
    for file in [encrypted(&parts, 1), plain(&parts)] {
        assert_eq!(peek(&[]), Err(BackupError::NotABackup));
        for n in 1..file.len() {
            assert_eq!(
                open(&file[..n], Some(PASSPHRASE)),
                Err(BackupError::CutShort),
                "{n} of {} bytes",
                file.len()
            );
        }
    }
}

#[test]
fn a_file_with_one_changed_byte_never_opens() {
    let parts = [
        Part::new(PartKind::Settings, r#"{"a":1}"#.to_owned()),
        Part::new(PartKind::Skills, r#"{"skills":[]}"#.to_owned()),
    ];
    for file in [encrypted(&parts, 1), plain(&parts)] {
        for at in 0..file.len() {
            for bit in [0x01, 0x20, 0x80] {
                let mut changed = file.clone();
                changed[at] ^= bit;
                let result = open(&changed, Some(PASSPHRASE));
                assert!(result.is_err(), "byte {at}, bit {bit:#x} opened");
                if at >= 56 {
                    assert_eq!(result, Err(BackupError::Damaged), "byte {at}");
                }
            }
        }
        let longer = [file.as_slice(), b"\n"].concat();
        assert_eq!(open(&longer, Some(PASSPHRASE)), Err(BackupError::Damaged));
    }
}

/// Somebody who changes an encrypted file on purpose makes its checksum right again. The
/// encryption still notices, also a change in the bytes that are not encrypted.
#[test]
fn an_encrypted_file_changed_on_purpose_never_opens() {
    let file = encrypted(&[Part::new(PartKind::Settings, r#"{"a":1}"#.to_owned())], 1);
    for at in 10..file.len() - 32 {
        let mut changed = file.clone();
        changed[at] ^= 1;
        let result = open(&rechecked(&changed), Some(PASSPHRASE));
        assert!(
            matches!(
                result,
                Err(BackupError::WrongPassphrase
                    | BackupError::Malformed { .. }
                    | BackupError::TooCostly
                    | BackupError::CutShort
                    | BackupError::Damaged)
            ),
            "byte {at}: {result:?}"
        );
    }
}

// ---- other versions ------------------------------------------------------------------------

#[test]
fn a_newer_format_is_named_and_a_damaged_one_is_not_taken_for_newer() {
    let mut file = plain(&[]);
    file[9] = 2;
    assert_eq!(peek(&file), Err(BackupError::Damaged));
    assert_eq!(
        peek(&rechecked(&file)),
        Err(BackupError::NewerFormat { found: 2 })
    );
    // Whatever a later format puts between the first ten bytes and the checksum.
    let mut other = b"JARVISBK".to_vec();
    other.extend(700u16.to_be_bytes());
    other.extend([0xAB; 5]);
    assert_eq!(
        open(&with_checksum(other), Some(PASSPHRASE)),
        Err(BackupError::NewerFormat { found: 700 })
    );
    let mut zero = plain(&[]);
    zero[9] = 0;
    assert_eq!(peek(&rechecked(&zero)), Err(BackupError::Damaged));
}

#[test]
fn parts_of_a_newer_jarvis_are_left_out_and_counted() {
    let file = forged(&[
        ("settings", 2, b"\x00\xFFnot even text"),
        ("skills", 1, br#"{"skills":[]}"#),
        ("a kind of the future", 7, b"{}"),
        ("another", 1, b""),
    ]);
    let contents = open(&file, None).unwrap();
    assert_eq!(contents.newer, [PartKind::Settings]);
    assert_eq!(contents.unknown, 2);
    let kinds: Vec<PartKind> = contents.parts.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, [PartKind::Skills]);
}

// ---- made to do harm -----------------------------------------------------------------------

#[test]
fn a_huge_file_is_refused_by_its_length() {
    let mut huge = plain(&[]);
    huge.resize(MAX_FILE_BYTES + 1, 0);
    assert_eq!(peek(&huge), Err(BackupError::TooLarge));
    // One that only says it is huge is not all there.
    let mut lie = plain(&[]);
    lie[52..56].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(peek(&rechecked(&lie)), Err(BackupError::CutShort));
}

#[test]
fn the_largest_file_that_is_written_can_be_read() {
    // 16 MiB of content, 56 bytes before it, 16 of the cipher and 32 of the checksum after it.
    assert_eq!(MAX_FILE_BYTES, 16_777_216 + 56 + 16 + 32);
    const PART: usize = 8 * 1024 * 1024;
    let parts = |second: usize| {
        [(PartKind::Skills, PART), (PartKind::Workflows, second)]
            .map(|(kind, bytes)| Part::new(kind, format!(r#""{}""#, "x".repeat(bytes - 2))))
    };
    // What the list takes, measured with lengths of as many digits.
    let list = plain(&parts(PART - 1_000)).len() - 56 - 32 - (2 * PART - 1_000);
    let full = parts(PART - list);
    let file = encrypted(&full, 1);
    assert_eq!(file.len(), MAX_FILE_BYTES);
    assert_eq!(open(&file, Some(PASSPHRASE)).unwrap().parts, full);
    assert_eq!(
        seal(&made(), &parts(PART - list + 1), Protection::None, &[]),
        Err(BackupError::TooLarge)
    );
}

/// The bytes between the version and the content: nothing in them is left unread.
#[test]
fn a_header_that_contradicts_itself_is_refused() {
    let unknown = Err(BackupError::Malformed {
        what: "an unknown kind of protection",
    });
    let file = plain(&[]);
    for at in 10..52 {
        let mut changed = file.clone();
        changed[at] = 2;
        let expected = if at < 12 {
            unknown
        } else {
            // The cost, the salt and the nonce of a key, in a file that has none.
            Err(BackupError::Malformed {
                what: "a key's numbers without a key",
            })
        };
        assert_eq!(peek(&rechecked(&changed)), expected, "byte {at}");
    }
    let mut changed = encrypted(&[], 1);
    changed[11] = 1;
    assert_eq!(peek(&rechecked(&changed)), unknown);
}

#[test]
fn a_later_jarvis_may_have_32_parts_and_no_more() {
    let names: Vec<String> = (0..33).map(|i| format!("kind of the future {i}")).collect();
    let parts: Vec<(&str, u32, &[u8])> =
        names.iter().map(|n| (n.as_str(), 1, &b"{}"[..])).collect();
    assert_eq!(open(&forged(&parts[..32]), None).unwrap().unknown, 32);
    assert_eq!(
        open(&forged(&parts), None),
        Err(BackupError::Malformed {
            what: "too many parts"
        })
    );
}

#[test]
fn full_settings_and_a_full_history_are_read() {
    // A level for each of 500 apps: the most the shell takes over.
    let app = |i: usize| serde_json::json!({ "bundle_id_prefix": format!("com.example.{i:0100}"), "name": "x".repeat(60), "level": "trusted" });
    let json = serde_json::json!({ "app_trust": (0..500).map(app).collect::<Vec<_>>() });
    let parts = [Part::new(PartKind::Settings, json.to_string())];
    assert_eq!(open(&plain(&parts), None).unwrap().parts, parts);

    // 200 past tasks of 70 values each with 3 MiB of text: more than the shell ever writes.
    let task = serde_json::json!({ "steps": vec!["x"; 70], "summary": "x".repeat(15_700) });
    let json = serde_json::json!({ "records": vec![task; 200] }).to_string();
    assert!(json.len() > 3 * 1024 * 1024);
    let parts = [Part::new(PartKind::History, json)];
    assert_eq!(open(&plain(&parts), None).unwrap().parts, parts);
}

#[test]
fn small_text_that_becomes_large_objects_is_refused_before_it_is_parsed() {
    let many = |item: &str, n: usize| format!("[{}]", vec![item; n].join(","));
    let bombs = [
        // Six megabytes of the smallest objects: gigabytes once they are skills.
        (
            "skills",
            format!(r#"{{"skills":{}}}"#, many("{}", 2_000_000)),
        ),
        ("skills", format!(r#"{{"skills":{}}}"#, many("[]", 100_000))),
        (
            "workflows",
            format!(r#"{{"workflows":{}}}"#, many(r#"{"a":0}"#, 90_000)),
        ),
        (
            "routines",
            format!(r#"{{"flows":{{"flows":{}}}}}"#, many("0", 200_001)),
        ),
        (
            "settings",
            format!(r#"{{"app_trust":{}}}"#, many(r#"{"id":"a"}"#, 6_000)),
        ),
        (
            "history",
            format!(r#"{{"records":{}}}"#, many("{}", 20_000)),
        ),
        // Containers inside each other.
        ("settings", "[".repeat(100_000)),
        ("history", r#"{"a":"#.repeat(17)),
        // One long text where a short one belongs.
        ("settings", format!(r#"{{"x":"{}"}}"#, "x".repeat(300_000))),
    ];
    for (kind, json) in bombs {
        assert_eq!(
            open(&forged(&[(kind, 1, json.as_bytes())]), None),
            Err(BackupError::Malformed {
                what: "a part larger than Jarvis makes it"
            }),
            "{kind}: {}…",
            &json[..40.min(json.len())]
        );
    }
}

#[test]
fn a_file_that_asks_for_endless_work_is_refused_before_any() {
    let file = encrypted(&[], 1);
    let t = jarvis_testkit::CpuTimer::now();
    for (what, at, value) in [
        ("4 TiB of memory", 12, u32::MAX),
        ("four billion passes", 16, u32::MAX),
        ("four billion lanes", 20, u32::MAX),
        ("no memory", 12, 0),
        ("no passes", 16, 0),
        ("no lanes", 20, 0),
    ] {
        let mut asks = file.clone();
        asks[at..at + 4].copy_from_slice(&value.to_be_bytes());
        assert_eq!(
            open(&rechecked(&asks), Some(PASSPHRASE)),
            Err(BackupError::TooCostly),
            "{what}"
        );
    }
    // Six refusals; one key at the standard cost alone takes longer.
    assert!(t.elapsed() < std::time::Duration::from_millis(50));
}

#[test]
fn a_file_whose_list_lies_is_refused() {
    let part = br#"{"skills":[]}"#;
    let list = |entries: &str| format!(r#"{{"made_ms":1,"app":"1","parts":[{entries}]}}"#);
    let entry = |bytes: usize, sha: &str| {
        format!(r#"{{"kind":"skills","version":1,"bytes":{bytes},"sha256":"{sha}"}}"#)
    };
    let good = entry(part.len(), &hex(part));
    assert!(open(&forged_with_list(list(&good).as_bytes(), part), None).is_ok());
    for (what, entries, content) in [
        (
            "a wrong checksum",
            entry(part.len(), &hex(b"else")),
            &part[..],
        ),
        ("no checksum", entry(part.len(), ""), &part[..]),
        (
            "longer than the file",
            entry(part.len() + 1, &hex(part)),
            &part[..],
        ),
        ("endless", entry(4_294_967_295, &hex(part)), &part[..]),
        (
            "something left over",
            good.clone(),
            &br#"{"skills":[]} "#[..],
        ),
        (
            "the same part twice",
            format!("{good},{good}"),
            &br#"{"skills":[]}{"skills":[]}"#[..],
        ),
        (
            "version 0",
            good.replace(r#""version":1"#, r#""version":0"#),
            &part[..],
        ),
    ] {
        let file = forged_with_list(list(&entries).as_bytes(), content);
        assert!(
            matches!(open(&file, None), Err(BackupError::Malformed { .. })),
            "{what}: {:?}",
            open(&file, None)
        );
    }
    // No list, or one that is none.
    for body in [
        &b""[..],
        b"\x00",
        b"\xFF\xFF\xFF\xFF",
        b"\x00\x00\x00\x02[]",
        b"\x00\x00\x00\x02{}",
        b"\x00\x00\x00\x04nul\xFF",
    ] {
        assert!(matches!(
            open(&forged_body(body), None),
            Err(BackupError::Malformed { .. })
        ));
    }
}

#[test]
fn what_is_written_can_be_read_and_the_rest_is_refused_when_written() {
    let big = format!(r#""{}""#, "x".repeat(300_000));
    let parts = [Part::new(PartKind::Settings, big)];
    assert_eq!(
        seal(&made(), &parts, Protection::None, &[]),
        Err(BackupError::PartTooLarge {
            kind: PartKind::Settings
        })
    );
    // Three parts that are each allowed and too much together.
    let eight = |kind| Part::new(kind, format!(r#""{}""#, "x".repeat(8 * 1024 * 1024 - 2)));
    let parts = [
        eight(PartKind::Skills),
        eight(PartKind::Workflows),
        eight(PartKind::Routines),
    ];
    assert_eq!(
        seal(&made(), &parts, Protection::None, &[]),
        Err(BackupError::TooLarge)
    );
}

#[test]
fn what_a_file_says_about_itself_is_short_plain_text() {
    let list = r#"{"made_ms":18446744073709551615,"app":"1.0\u202e<b>evil\n and much longer than a version","parts":[]}"#;
    let contents = open(&forged_with_list(list.as_bytes(), b""), None).unwrap();
    assert_eq!(contents.made.app, "1.0bevilandmuchlongertha");
    assert_eq!(contents.made.at_ms, u64::MAX);
}
