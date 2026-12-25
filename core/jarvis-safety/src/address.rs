//! A web address: the one in the owner's request, and the one a model types into Safari's
//! address field. Both are opened with `open_url` (REAL-4): it needs neither the field nor the
//! keyboard, and it has checks and a question of its own.
//!
//! This is narrower than [`crate::shape::link_shaped`], which asks about everything that might
//! be a link, `file.txt` and `Mr.Smith` too. Here a word that is no address would be opened, or
//! named to the model as something to open.

use crate::evaluate::owner_gave_url;
use crate::flow::{url_destination, FlowContext};
use crate::validate::{url_scheme, validate_url};

/// How the address of a site ends when it is written without `https://`: the endings most sites
/// have. `example` is kept free for examples (RFC 2606); it leads nowhere.
///
/// Neither here nor in [`COUNTRIES`], so that a file, a time or a word is no address: endings
/// that files have too (`md`, `rs`, `sh`, `py`, `cc`, `zip`, `mov`), `am` and `pm`, `so` and
/// `as`. Such an address is known by its `https://` or `www.`.
const ENDINGS: &[&str] = &[
    "academy", "agency", "ai", "app", "art", "bank", "biz", "blog", "center", "city", "cloud",
    "club", "com", "design", "dev", "digital", "edu", "eu", "events", "example", "fm", "fun",
    "gov", "group", "info", "int", "io", "jobs", "life", "link", "live", "media", "mil", "mobi",
    "museum", "net", "news", "one", "online", "org", "page", "pro", "school", "shop", "site",
    "social", "space", "store", "studio", "tech", "today", "top", "travel", "tv", "vip", "website",
    "wiki", "work", "world", "xyz",
];

/// The endings of countries and regions.
const COUNTRIES: &[&str] = &[
    "ad", "ae", "af", "al", "ao", "ar", "at", "au", "az", "ba", "bd", "be", "bg", "bh", "bo", "br",
    "by", "bz", "ca", "cat", "ch", "ci", "cl", "cm", "cn", "co", "cr", "cu", "cy", "cz", "de",
    "dk", "do", "dz", "ec", "ee", "eg", "es", "et", "fi", "fj", "fo", "fr", "ga", "ge", "gg", "gh",
    "gl", "gr", "gt", "hk", "hn", "hr", "ht", "hu", "id", "ie", "il", "im", "in", "iq", "ir", "is",
    "it", "je", "jm", "jo", "jp", "ke", "kg", "kh", "kr", "kw", "kz", "la", "lb", "li", "lk", "lt",
    "lu", "lv", "ly", "ma", "mc", "me", "mg", "mk", "ml", "mm", "mn", "mo", "mt", "mu", "mv", "mx",
    "my", "mz", "na", "ng", "ni", "nl", "no", "np", "nu", "nz", "om", "pa", "pe", "ph", "pk", "pl",
    "pr", "ps", "pt", "qa", "re", "ro", "ru", "rw", "sa", "sc", "sd", "se", "sg", "si", "sk", "sm",
    "sn", "su", "sv", "sy", "th", "tj", "tk", "tm", "tn", "to", "tr", "tt", "tw", "tz", "ua", "ug",
    "uk", "us", "uy", "uz", "va", "ve", "vn", "ws", "ye", "za", "zm", "zw",
];

/// The host of `word`, an address written without its scheme (`host[:port][/path]`); `None` for
/// anything else, an e-mail address included (`@` is in no host).
fn bare_host(word: &str) -> Option<&str> {
    let authority = word.split(['/', '?', '#']).next()?;
    let host = match authority.split_once(':') {
        Some((host, port)) => {
            let number = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
            number.then_some(host)?
        }
        None => authority,
    };
    let label = |l: &str| {
        let letters = l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        !l.is_empty() && letters && !l.starts_with('-') && !l.ends_with('-')
    };
    (host.contains('.') && host.split('.').all(label)).then_some(host)
}

/// Four numbers up to 255: `192.168.0.1`.
fn is_ip_number(host: &str) -> bool {
    host.split('.').count() == 4 && host.split('.').all(|n| n.parse::<u8>().is_ok())
}

/// Whether `host` is the name of a site: `www.` and any ending, or an ending that is known and
/// written small (`Remember the milk.In the evening` is a missing space), and a name before it
/// that is not only numbers (`10.30.it`).
fn is_site_name(host: &str) -> bool {
    let Some((name, ending)) = host.rsplit_once('.') else {
        return false;
    };
    let www = name
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("www."));
    let lettered = |t: &str| t.bytes().any(|b| b.is_ascii_alphabetic());
    let known = ENDINGS.contains(&ending) || COUNTRIES.contains(&ending);
    (www && lettered(ending)) || (known && lettered(name))
}

/// `text` as the address `open_url` opens, when it is one web address and nothing else: with
/// `http://` or `https://`, or a site's name with a known ending (`https` is put before it), or
/// an IP number (`http`: what stands in the owner's home has no certificate). `None` for words, an
/// e-mail address, a file's name, another scheme, and an address with a user name or a password
/// in it.
pub fn web_address(text: &str) -> Option<String> {
    let word = text.trim();
    let scheme = url_scheme(word).filter(|s| {
        // `example.com:8443` has a port, not a scheme.
        word.get(s.len()..).is_some_and(|r| r.starts_with("://"))
    });
    let url = match scheme.as_deref() {
        Some("http" | "https") => word.to_owned(),
        Some(_) => return None,
        None => match bare_host(word)? {
            host if is_ip_number(host) => format!("http://{word}"),
            host if is_site_name(host) => format!("https://{word}"),
            _ => return None,
        },
    };
    let opens =
        validate_url(&url).is_ok() && matches!(url_destination(&url), FlowContext::Site { .. });
    opens.then_some(url)
}

/// The words of `text` an address can be: split at white space, brackets and quotes, without
/// what a sentence puts around them.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let between = |c: char| {
        c.is_whitespace()
            || "()[]{}<>\"'`\u{201C}\u{201D}\u{201E}\u{2018}\u{2019}\u{201A}\u{00AB}\u{00BB}"
                .contains(c)
    };
    text.split(between)
        .map(|w| w.trim_end_matches(['.', ',', ';', '!', '?', ':', '\u{2026}']))
        .filter(|w| !w.is_empty())
}

/// The first web address in the owner's own words, as `open_url` opens it ([`web_address`]). An
/// IP number counts only with a port, a path or a scheme: alone it can be a version.
pub fn address_in(text: &str) -> Option<String> {
    words(text)
        .filter(|w| !is_ip_number(w))
        .find_map(web_address)
}

/// What `open_url` opens for `typed`, the text of a `type` into a browser's address field; `None`
/// when it is no address and is typed. Where the owner wrote the same address with its scheme, it
/// is opened as they wrote it: `http://` and `https://` can be two different pages.
pub fn typed_address(typed: &str, owner: &[&str]) -> Option<String> {
    let url = web_address(typed)?;
    let typed = typed.trim();
    let theirs = ["https://", "http://"]
        .iter()
        .map(|scheme| format!("{scheme}{typed}"))
        .find(|u| owner_gave_url(u, owner));
    Some(theirs.unwrap_or(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_address_is_and_what_not() {
        for (text, url) in [
            (
                "http://127.0.0.1:60182/kettles",
                "http://127.0.0.1:60182/kettles",
            ),
            (" https://news.example ", "https://news.example"),
            (
                "HTTPS://News.Example/a?b=1#c",
                "HTTPS://News.Example/a?b=1#c",
            ),
            ("example.com", "https://example.com"),
            ("Example.com/menu", "https://Example.com/menu"),
            (
                "en.wikipedia.org/wiki/Kettle?x=1",
                "https://en.wikipedia.org/wiki/Kettle?x=1",
            ),
            ("example.com:8443/x", "https://example.com:8443/x"),
            ("www.docs.rs", "https://www.docs.rs"),
            ("bbc.co.uk", "https://bbc.co.uk"),
            ("my-shop.de", "https://my-shop.de"),
            ("127.0.0.1:60182/kettles", "http://127.0.0.1:60182/kettles"),
            ("192.168.0.1", "http://192.168.0.1"),
            ("medium.com/@ada", "https://medium.com/@ada"),
        ] {
            assert_eq!(web_address(text).as_deref(), Some(url), "{text}");
        }
        for text in [
            // Words, numbers, times.
            "",
            "blue kettles",
            "kettles",
            "3.5",
            "v1.2.3",
            "10.30.it",
            "1.2.3.4.5",
            "300.1.1.1",
            "e.g",
            "Mr.Smith",
            "a.k.a",
            "Will.i.am",
            "milk.In",
            "example.com and more",
            "example",
            "example.",
            ".com",
            "a..com",
            "-a.com",
            // Files.
            "report.pdf",
            "notes.md",
            "main.rs",
            "archive.zip",
            "clip.mov",
            "photo.jpeg",
            // An e-mail address, a user name or a password in the address.
            "ada@example.com",
            "ada@example.com/x",
            "https://ada:secret@example.com",
            "ada:secret@example.com",
            "https://ada@example.com/",
            // Other schemes, and nothing behind one.
            "mailto:ada@example.com",
            "tel:5550107788",
            "javascript:alert(1)",
            "ftp://example.com",
            "sms://example.com",
            "https://",
            "https:///x",
            "http://kettles",
            // Not one word a browser could open.
            "https://example.com/a b",
            "https://ex\u{200B}ample.com",
            "example.com:port",
            "example.com:",
            "ex\u{E4}mple.com",
        ] {
            assert_eq!(web_address(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_address_in_a_request() {
        for (request, url) in [
            (
                "Open http://127.0.0.1:60182/kettles in Safari and tell me what the blue kettle costs",
                Some("http://127.0.0.1:60182/kettles"),
            ),
            (
                "When does it open? The library's site is https://elm.example/libraries.",
                Some("https://elm.example/libraries"),
            ),
            ("Fill in the form at (example.com/form)!", Some("https://example.com/form")),
            ("\u{201E}example.com\u{201C} bitte \u{F6}ffnen", Some("https://example.com")),
            ("What's on example.com's front page?", Some("https://example.com")),
            ("Compare a-shop.com, and b-shop.com", Some("https://a-shop.com")),
            ("Open the router's page 192.168.0.1:8080", Some("http://192.168.0.1:8080")),
            ("Mail ada@example.com that I am late", None),
            ("Send report.pdf to Ada", None),
            ("Set the timer to 3.5 minutes", None),
            ("Is version 10.0.0.1 out?", None),
            ("Turn off Wi-Fi", None),
            ("Log in at https://ada:secret@example.com", None),
        ] {
            assert_eq!(address_in(request).as_deref(), url, "{request}");
        }
    }

    /// The scheme the owner wrote is kept when the model leaves it out; another address of theirs
    /// says nothing about this one.
    #[test]
    fn a_typed_address_opens_as_the_owner_wrote_it() {
        let owner = ["Open http://127.0.0.1:60182/kettles, then http://plain.example/a"];
        for (typed, url) in [
            ("127.0.0.1:60182/kettles", "http://127.0.0.1:60182/kettles"),
            ("plain.example/a", "http://plain.example/a"),
            ("plain.example", "https://plain.example"),
            ("https://plain.example/a", "https://plain.example/a"),
            ("news.example", "https://news.example"),
        ] {
            assert_eq!(
                typed_address(typed, &owner).as_deref(),
                Some(url),
                "{typed}"
            );
        }
        assert_eq!(typed_address("blue kettles", &owner), None);
    }
}
