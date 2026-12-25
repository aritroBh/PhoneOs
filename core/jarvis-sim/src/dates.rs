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

/// The days of the week, from the first.
pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Minutes of a day.
pub const DAY: i64 = 24 * 60;

/// A day, or a time on it. An earlier one is less; a day comes before the times on it.
///
/// Time is what the phone's clock shows. The clocks do not change in the weeks the tasks are
/// about, so minutes can be added to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
        if parts.next().is_some() || !(1..=12).contains(&month) {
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
        let when = Self {
            year,
            month,
            day,
            time,
        };
        // There is no 30 February.
        (Self::of_number(when.number()).day == day).then_some(when)
    }

    /// Days since the beginning of 1970 (the civil calendar, a year counted from March so
    /// that the leap day is its last).
    pub fn number(&self) -> i64 {
        let month = i64::try_from(self.month).unwrap_or(1);
        let year = if month <= 2 { self.year - 1 } else { self.year };
        let era = year.div_euclid(400);
        let of_era = year.rem_euclid(400);
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + self.day - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }

    /// The day `number` days after the first one of 1970.
    pub fn of_number(number: i64) -> Self {
        let shifted = number + 719_468;
        let (era, of_era) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
        let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let day = of_year - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        Self {
            year: year + era * 400 + i64::from(month <= 2),
            month: usize::try_from(month).unwrap_or(1),
            day,
            time: None,
        }
    }

    /// Minutes since the beginning of 1970 (for a day: of its first).
    pub fn minutes(&self) -> i64 {
        let (hour, minute) = self.time.unwrap_or_default();
        self.number() * DAY + i64::from(hour * 60 + minute)
    }

    /// The time `minutes` minutes after the beginning of 1970.
    pub fn of_minutes(minutes: i64) -> Self {
        let of_day = u32::try_from(minutes.rem_euclid(DAY)).unwrap_or(0);
        Self {
            time: Some((of_day / 60, of_day % 60)),
            ..Self::of_number(minutes.div_euclid(DAY))
        }
    }

    /// The day, without the time.
    pub fn day(self) -> Self {
        Self { time: None, ..self }
    }

    /// 0 for Sunday to 6 for Saturday.
    pub fn weekday(&self) -> usize {
        usize::try_from((self.number() + 4).rem_euclid(7)).unwrap_or(0)
    }

    /// `Friday`.
    pub fn weekday_name(&self) -> &'static str {
        WEEKDAYS.get(self.weekday()).copied().unwrap_or_default()
    }

    /// `2026-03-13` or `2026-03-13T13:00`.
    pub fn iso(&self) -> String {
        let day = format!("{:04}-{:02}-{:02}", self.year, self.month, self.day);
        match self.time {
            None => day,
            Some((hour, minute)) => format!("{day}T{hour:02}:{minute:02}"),
        }
    }

    /// `Fri 2026-03-13` or `Fri 2026-03-13T13:00`, as the answers of the tools write it.
    pub fn stamp(&self) -> String {
        let name = self.weekday_name();
        format!("{} {}", name.get(..3).unwrap_or(name), self.iso())
    }

    /// `Friday, March 13`.
    pub fn day_name(&self) -> String {
        let month = MONTHS.get(self.month - 1).copied().unwrap_or_default();
        format!("{}, {month} {}", self.weekday_name(), self.day)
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

/// When an event is, as the Calendar app writes it: `7:30 – 10:00 PM`, `11:00 AM – 1:00 PM`,
/// `all-day` for a day. Without an end it lasts an hour, as a new one does.
pub fn span(start: &When, end: Option<&When>) -> String {
    if start.time.is_none() {
        return "all-day".to_owned();
    }
    let later = When::of_minutes(start.minutes() + 60);
    let (from, to) = (start.clock(), end.unwrap_or(&later).clock());
    let half = |clock: &str| clock.split(' ').next_back().map(str::to_owned);
    let from = match from.split_once(' ') {
        Some((short, _)) if half(&from) == half(&to) => short.to_owned(),
        _ => from,
    };
    format!("{from} \u{2013} {to}")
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
            "2026-02-29",
            "2026-03-32",
            "2026-03-10T25:00",
            "2026-03-10T9",
        ] {
            assert_eq!(When::parse(bad), None, "{bad}");
        }
    }
    #[test]
    fn days_and_minutes_are_counted() {
        let when = |s: &str| When::parse(s).unwrap();
        // Every day of eight years, a leap year among them, and back.
        let first = when("2024-01-01").number();
        for n in first..first + 8 * 366 {
            let day = When::of_number(n);
            assert_eq!(day.number(), n);
            assert_eq!(When::parse(&day.iso()), Some(day));
        }
        let start = when("2026-02-28T23:30");
        assert_eq!(
            When::of_minutes(start.minutes() + 45).iso(),
            "2026-03-01T00:15"
        );
        assert_eq!(when("2026-03-13T13:00").stamp(), "Fri 2026-03-13T13:00");
        assert_eq!(when("2026-03-15").stamp(), "Sun 2026-03-15");
        assert!(when("2026-03-13") < when("2026-03-13T00:00"));
        assert!(when("2026-03-13T23:59") < when("2026-03-14"));
        for (start, end, says) in [
            (
                "2026-03-13T19:30",
                "2026-03-13T22:00",
                "7:30 \u{2013} 10:00 PM",
            ),
            (
                "2026-03-13T11:00",
                "2026-03-13T13:00",
                "11:00 AM \u{2013} 1:00 PM",
            ),
            ("2026-03-13T11:30", "", "11:30 AM \u{2013} 12:30 PM"),
            ("2026-03-14", "", "all-day"),
        ] {
            assert_eq!(span(&when(start), When::parse(end).as_ref()), says);
        }
    }
}
