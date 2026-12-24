//! The three shapes of time a tool takes (`ParamKind::Date`, `DateTime`, `Duration`), checked
//! before the owner is asked or the tool is called: a value that is not one, or names a day or
//! a time that does not exist, is refused with the reason and never repaired by guessing. The
//! core has no clock and no time zone: whether a time is in the past, or skipped by the
//! phone's daylight saving, is the tool's to say.

/// The shape a day is written in, as the model is told.
pub(crate) const DATE_SHAPE: &str = "YYYY-MM-DD";
/// The shape a local time on a day is written in.
pub(crate) const DATE_TIME_SHAPE: &str = "YYYY-MM-DDTHH:MM";
/// The shape a length of time is written in.
pub(crate) const DURATION_SHAPE: &str = "HH:MM:SS";

/// `text` as a day in [`DATE_SHAPE`], or why it is not one.
pub(crate) fn date(text: &str) -> Result<String, String> {
    let t = text.trim();
    let (y, m, d) = ymd(t).ok_or_else(|| {
        if t.len() > DATE_SHAPE.len() && t.get(..10).and_then(ymd).is_some() {
            format!("give only the day, as {DATE_SHAPE}")
        } else {
            format!("write the day as {DATE_SHAPE}")
        }
    })?;
    check_day(y, m, d)?;
    Ok(t.to_owned())
}

/// `text` as a local time on a day in [`DATE_TIME_SHAPE`], or why it is not one. Two other
/// spellings of the same value are accepted, nothing more: a space for the `T`, and seconds
/// that are zero.
pub(crate) fn date_time(text: &str) -> Result<String, String> {
    let t = text.trim();
    let shape = || format!("write the day and time as {DATE_TIME_SHAPE}");
    let day = t.get(..10).ok_or_else(shape)?;
    let (y, m, d) = ymd(day).ok_or_else(shape)?;
    let rest = t.get(10..).unwrap_or_default();
    if rest.is_empty() {
        return Err(format!("the time is missing: {}", shape()));
    }
    let clock = rest
        .strip_prefix(['T', 't', ' '])
        .ok_or_else(shape)?
        .to_owned();
    let (time, after) = (clock.get(..5), clock.get(5..).unwrap_or_default());
    let (h, min) = time.and_then(hm).ok_or_else(shape)?;
    match after {
        "" | ":00" => {}
        z if z.starts_with(['Z', 'z', '+', '-']) || z.starts_with(":00") => {
            return Err(format!(
                "leave out the time zone, times are the phone's own: {}",
                shape()
            ));
        }
        _ => return Err(shape()),
    }
    check_day(y, m, d)?;
    if h > 23 {
        return Err(format!("there is no hour {h}: hours go from 00 to 23"));
    }
    if min > 59 {
        return Err(format!(
            "there is no minute {min}: minutes go from 00 to 59"
        ));
    }
    Ok(format!("{day}T{h:02}:{min:02}"))
}

/// `text` as a length of time in [`DURATION_SHAPE`], or why it is not one: one second to under
/// a day. One digit of hours is accepted (`0:10:00`), two parts are not: `10:00` could be ten
/// minutes or ten hours.
pub(crate) fn duration(text: &str) -> Result<String, String> {
    let shape = || format!("write the length as {DURATION_SHAPE}, ten minutes is 00:10:00");
    let mut parts = text.trim().split(':');
    let (Some(h), Some(m), Some(s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(shape());
    };
    if h.len() > 2 || m.len() != 2 || s.len() != 2 {
        return Err(shape());
    }
    let (Some(h), Some(m), Some(s)) = (digits(h), digits(m), digits(s)) else {
        return Err(shape());
    };
    if h > 23 || m > 59 || s > 59 {
        return Err(format!("no longer than 23:59:59: {}", shape()));
    }
    if h == 0 && m == 0 && s == 0 {
        return Err("the length is zero".to_owned());
    }
    Ok(format!("{h:02}:{m:02}:{s:02}"))
}

/// A number written with exactly the digits of `text` (ASCII digits only).
fn digits(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn ymd(text: &str) -> Option<(u32, u32, u32)> {
    if text.len() != DATE_SHAPE.len() || !text.is_ascii() {
        return None;
    }
    let mut parts = text.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    Some((digits(y)?, digits(m)?, digits(d)?))
}

fn hm(text: &str) -> Option<(u32, u32)> {
    let (h, m) = text.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    Some((digits(h)?, digits(m)?))
}

/// Days in month `m` of year `y` (Gregorian), 0 for a month that does not exist.
fn days_in(y: u32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400)) => 29,
        2 => 28,
        _ => 0,
    }
}

fn check_day(y: u32, m: u32, d: u32) -> Result<(), String> {
    let last = days_in(y, m);
    if last == 0 {
        return Err(format!("there is no month {m}: months go from 01 to 12"));
    }
    if d == 0 || d > last {
        return Err(format!(
            "there is no day {d} in {y:04}-{m:02}: that month has {last} days"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_that_exist_pass_and_others_say_why() {
        for ok in ["2026-12-25", "2028-02-29", "2000-02-29", " 2026-01-31 "] {
            assert_eq!(date(ok).unwrap(), ok.trim());
        }
        for (bad, why) in [
            ("2026-02-29", "that month has 28 days"),
            ("2100-02-29", "that month has 28 days"),
            ("2026-04-31", "that month has 30 days"),
            ("2026-13-01", "there is no month 13"),
            ("2026-00-10", "there is no month 0"),
            ("2026-05-00", "there is no day 0"),
            ("Friday", "write the day as YYYY-MM-DD"),
            ("25/12/2026", "write the day as YYYY-MM-DD"),
            ("2026-1-5", "write the day as YYYY-MM-DD"),
            ("12026-12-25", "write the day as YYYY-MM-DD"),
            ("２０２６-12-25", "write the day as YYYY-MM-DD"),
            ("", "write the day as YYYY-MM-DD"),
            ("2026-12-25T19:00", "give only the day"),
        ] {
            let e = date(bad).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn a_length_has_all_three_parts() {
        for (given, kept) in [
            ("00:10:00", "00:10:00"),
            ("0:00:30", "00:00:30"),
            (" 23:59:59 ", "23:59:59"),
        ] {
            assert_eq!(duration(given).unwrap(), kept);
        }
        for (bad, why) in [
            ("10:00", "write the length as HH:MM:SS"),
            ("10", "write the length as HH:MM:SS"),
            ("10 minutes", "write the length as HH:MM:SS"),
            ("PT10M", "write the length as HH:MM:SS"),
            ("00:10:00:00", "write the length as HH:MM:SS"),
            ("-1:10:00", "write the length as HH:MM:SS"),
            ("٠٠:١٠:٠٠", "write the length as HH:MM:SS"),
            ("", "write the length as HH:MM:SS"),
            ("24:00:00", "no longer than 23:59:59"),
            ("00:90:00", "no longer than 23:59:59"),
            ("00:00:00", "the length is zero"),
        ] {
            let e = duration(bad).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn times_are_local_whole_minutes() {
        for (given, kept) in [
            ("2026-12-25T19:00", "2026-12-25T19:00"),
            ("2026-12-25 19:00", "2026-12-25T19:00"),
            ("2026-12-25T00:00:00", "2026-12-25T00:00"),
            ("2026-12-25t23:59", "2026-12-25T23:59"),
        ] {
            assert_eq!(date_time(given).unwrap(), kept);
        }
        for (bad, why) in [
            ("2026-12-25", "the time is missing"),
            ("2026-12-25T19:00Z", "leave out the time zone"),
            ("2026-12-25T19:00+01:00", "leave out the time zone"),
            ("2026-12-25T19:00:00-05:00", "leave out the time zone"),
            ("2026-12-25T24:00", "there is no hour 24"),
            ("2026-12-25T19:60", "there is no minute 60"),
            ("2026-02-30T19:00", "there is no day 30"),
            ("2026-12-25T7pm", "write the day and time as"),
            ("2026-12-25T19:00:30", "write the day and time as"),
            ("tomorrow at 7", "write the day and time as"),
            ("Freitag 19 Uhr", "write the day and time as"),
            ("", "write the day and time as"),
        ] {
            let e = date_time(bad).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }
}
