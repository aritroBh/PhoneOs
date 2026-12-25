//! Days and times of the simulated phones: ISO 8601 in an app's state and in a tool's
//! arguments (`2026-03-13T13:00`), iOS's words on the screen (`Friday, March 13`, `1:00 PM`).

/// The months as iOS writes them.
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The days of the week, counted from the one 1970 began with.
const DAYS: [&str; 7] = [
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
];

/// A day, or a time on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct When {
    /// The year.
    pub year: i64,
    /// The month, from 1.
    pub month: usize,
    /// The day of the month, from 1.
    pub day: i64,
    /// Hour (0 to 23) and minute, when it is a time.
    pub time: Option<(u32, u32)>,
}

impl When {
    /// Reads `2026-03-13` or `2026-03-13T13:00` (whatever follows the minutes is left out).
    pub fn parse(text: &str) -> Option<Self> {
        let (day, time) = match text.split_once('T') {
            Some((d, t)) => (d, Some(t)),
            None => (text, None),
        };
        let mut parts = day.split('-');
        let year = parts.next()?.parse().ok()?;
        let month: usize = parts.next()?.parse().ok()?;
        let day = parts.next()?.parse().ok()?;
        if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return None;
        }
        let time = match time {
            None => None,
            Some(t) => {
                let mut parts = t.split(':');
                let hour = parts.next()?.parse().ok().filter(|h| *h < 24)?;
                let minute = parts.next()?.get(..2)?.parse().ok().filter(|m| *m < 60)?;
                Some((hour, minute))
            }
        };
        Some(Self {
            year,
            month,
            day,
            time,
        })
    }

    /// Days since the beginning of 1970 (the civil calendar, a year counted from March so
    /// that the leap day is its last).
    fn number(&self) -> i64 {
        let month = i64::try_from(self.month).unwrap_or(1);
        let year = if month <= 2 { self.year - 1 } else { self.year };
        let era = year.div_euclid(400);
        let of_era = year.rem_euclid(400);
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + self.day - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }

    /// `Friday, March 13`.
    pub fn day_name(&self) -> String {
        let of_week = usize::try_from(self.number().rem_euclid(7)).unwrap_or(0);
        let name = |list: &[&str], i: usize| list.get(i).copied().unwrap_or_default().to_owned();
        format!(
            "{}, {} {}",
            name(&DAYS, of_week),
            name(&MONTHS, self.month - 1),
            self.day
        )
    }

    /// `1:00 PM`, nothing for a whole day.
    pub fn clock(&self) -> String {
        let Some((hour, minute)) = self.time else {
            return String::new();
        };
        let half = if hour < 12 { "AM" } else { "PM" };
        format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
    }
}

/// `17:00` from the `5`, `00` and `PM` of three wheels.
pub fn time(hour: &str, minute: &str, half: &str) -> Option<String> {
    let hour: u32 = hour.parse().ok().filter(|h| (1..=12).contains(h))?;
    let minute: u32 = minute.parse().ok().filter(|m| *m < 60)?;
    let later = match half {
        "AM" => 0,
        "PM" => 12,
        _ => return None,
    };
    Some(format!("{:02}:{minute:02}", hour % 12 + later))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_reads_as_ios_writes_it() {
        for (iso, day, clock) in [
            ("2026-03-13T13:00", "Friday, March 13", "1:00 PM"),
            ("2026-03-10T00:05:30+01:00", "Tuesday, March 10", "12:05 AM"),
            ("2026-12-31T12:00", "Thursday, December 31", "12:00 PM"),
            ("2028-02-29", "Tuesday, February 29", ""),
            ("1970-01-01", "Thursday, January 1", ""),
        ] {
            let w = When::parse(iso).unwrap();
            assert_eq!(
                (w.day_name().as_str(), w.clock().as_str()),
                (day, clock),
                "{iso}"
            );
        }
        for (wheels, iso) in [
            (("1", "00", "PM"), "13:00"),
            (("12", "05", "AM"), "00:05"),
            (("12", "00", "PM"), "12:00"),
            (("9", "30", "AM"), "09:30"),
        ] {
            assert_eq!(time(wheels.0, wheels.1, wheels.2).as_deref(), Some(iso));
        }
        assert_eq!(time("13", "00", "PM"), None);
        for bad in [
            "",
            "tomorrow",
            "2026-13-01",
            "2026-03-10T25:00",
            "2026-03-10T9",
        ] {
            assert_eq!(When::parse(bad), None, "{bad}");
        }
    }
}
