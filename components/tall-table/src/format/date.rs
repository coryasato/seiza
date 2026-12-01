//! A date column's shown text set by its host (`format`): a named form
//! read from the source's ISO text (`docs/DECISIONS.md`, "Features",
//! 2026-12-01). A date reaches the table as `CellValue::Text`, written by
//! its source (`2025-03-14`, `2025-03-14 09:30:15.123 UTC`); the table
//! reads it strictly, by position, and writes the period it falls in. A
//! text it can't read is drawn as written, never as a wrong period. No
//! zone is converted: the period is the text's.

use crate::{CellValue, ColumnKind};

/// A date column's form (`format`): the period a value is shown as. A
/// `DATE` column takes Year to Week, a `TIMESTAMP` column all seven
/// ([`DateFormat::for_kind`]); a column of any other kind ignores one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DateFormat {
    /// `2025`.
    Year,
    /// `2025 Q1`.
    Quarter,
    /// `2025-03`.
    Month,
    /// `2025-W11`: ISO 8601's week and week-year (Monday 2024-12-30 is
    /// `2025-W01`).
    Week,
    /// `2025-03-14`: a timestamp's day.
    Day,
    /// `2025-03-14 09:30`, a zone kept as written after it.
    Minute,
    /// `2025-03-14 09:30:15`, a zone kept as written after it.
    Second,
}

impl DateFormat {
    /// Every form, in this order: a host's menu is built from it (or from
    /// [`DateFormat::for_kind`]), so it can't drift when one is added.
    pub const ALL: [DateFormat; 7] = [
        Self::Year,
        Self::Quarter,
        Self::Month,
        Self::Week,
        Self::Day,
        Self::Minute,
        Self::Second,
    ];

    /// The forms a column of `kind` takes: Year to Week for a date (Day
    /// would be its own text), all of them for a timestamp, none for any
    /// other kind.
    pub fn for_kind(kind: ColumnKind) -> &'static [DateFormat] {
        match kind {
            ColumnKind::Date => &Self::ALL[..4],
            ColumnKind::Timestamp => &Self::ALL,
            _ => &[],
        }
    }

    /// Its name, for a host's menu: `"Year"`, `"Quarter"`, ….
    pub fn label(self) -> &'static str {
        match self {
            Self::Year => "Year",
            Self::Quarter => "Quarter",
            Self::Month => "Month",
            Self::Week => "Week",
            Self::Day => "Day",
            Self::Minute => "Minute",
            Self::Second => "Second",
        }
    }

    /// How it shows 2025-03-14 09:30:15: `"2025"`, `"2025 Q1"`,
    /// `"2025-03"`, `"2025-W11"`, `"2025-03-14"`, `"2025-03-14 09:30"`,
    /// `"2025-03-14 09:30:15"`.
    pub fn example(self) -> &'static str {
        match self {
            Self::Year => "2025",
            Self::Quarter => "2025 Q1",
            Self::Month => "2025-03",
            Self::Week => "2025-W11",
            Self::Day => "2025-03-14",
            Self::Minute => "2025-03-14 09:30",
            Self::Second => "2025-03-14 09:30:15",
        }
    }

    /// Its place in [`DateFormat::ALL`].
    pub(crate) fn index(self) -> usize {
        self as usize
    }

    /// Whether it keeps a zone as written (Minute and Second).
    pub(crate) fn keeps_zone(self) -> bool {
        matches!(self, Self::Minute | Self::Second)
    }

    /// The text its column's width is shaped from: its example, and at
    /// Minute and Second the longest zone the reading takes after it, so a
    /// zoned column's cells aren't cut.
    pub(crate) fn widest(self) -> String {
        if self.keeps_zone() {
            format!("{} +00:00", self.example())
        } else {
            self.example().to_string()
        }
    }
}

/// A laid-out column's form (`format`): one its kind takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ColumnDate {
    pub(crate) form: DateFormat,
    /// A timestamp column's: its text has a time.
    pub(crate) timestamp: bool,
    #[cfg(test)]
    pub(crate) control: DateControl,
}

impl ColumnDate {
    /// `form` on a column of `kind`, if the kind takes it.
    pub(crate) fn new(form: DateFormat, kind: ColumnKind) -> Option<Self> {
        DateFormat::for_kind(kind).contains(&form).then_some(Self {
            form,
            timestamp: kind == ColumnKind::Timestamp,
            #[cfg(test)]
            control: DateControl::None,
        })
    }

    /// `value` as its form shows it: `None` for a value that isn't text
    /// (`NULL`, a float: drawn as the base draws them, never counted),
    /// `Some(None)` for a text that doesn't read (drawn as written, and
    /// counted).
    pub(crate) fn show(&self, value: &CellValue<'_>) -> Option<Option<ShownDate>> {
        let CellValue::Text(text) = value else {
            return None;
        };
        Some(self.show_text(text))
    }

    /// `text` as its form shows it, or `None` if it doesn't read.
    pub(crate) fn show_text(&self, text: &str) -> Option<ShownDate> {
        let date = Read::new(
            text,
            self.timestamp,
            #[cfg(test)]
            self.control,
        )?;
        Some(date.shown(
            self.form,
            #[cfg(test)]
            self.control,
        ))
    }
}

/// A date's shown text, and whether its value is its period's start: then
/// the form only dresses it, and its tooltip opens only if it's cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownDate {
    pub(crate) text: String,
    pub(crate) start: bool,
}

/// A text read as a date: its parts, each as written where the form copies
/// it.
struct Read<'a> {
    /// The year as written (its sign and digits).
    year_text: &'a str,
    /// The astronomical year (1 BC is 0).
    year: i64,
    month: u32,
    day: u32,
    /// `HH`, `MM`, and `SS` as written (`SS` `None` for `HH:MM`).
    hour: &'a str,
    minute: &'a str,
    second: Option<&'a str>,
    /// The fraction's digits (empty for none).
    fraction: &'a str,
    /// The zone as written, its leading space included (` UTC`, `Z`,
    /// `+01:00`), empty for none.
    zone: &'a str,
    /// DuckDB's ` (BC)`.
    bc: bool,
}

/// A year's characters at most (its sign included): past this, an i64's
/// arithmetic would be near its edge, and no source writes one.
const YEAR_CHARS: usize = 10;

impl<'a> Read<'a> {
    /// `text` read strictly, or `None` (`docs/DECISIONS.md`, "Features",
    /// 2026-12-01): a year (an optional `-` and digits, four characters or
    /// more), `-MM-DD` within the proleptic Gregorian calendar; with
    /// `timestamp`, a ` ` or `T`, `HH:MM` or `HH:MM:SS`, a fraction of 1–9
    /// digits after seconds, and a zone (` UTC`, `Z`, `±HH`, `±HHMM`,
    /// `±HH:MM`); and DuckDB's ` (BC)` right after the date, before any
    /// time (`0044-03-15 (BC) 09:30:00`, as DuckDB writes it).
    fn new(text: &'a str, timestamp: bool, #[cfg(test)] control: DateControl) -> Option<Self> {
        let bytes = text.as_bytes();
        // The year: an optional `-`, then digits up to the next `-`.
        let sign = usize::from(bytes.first() == Some(&b'-'));
        let digits = bytes[sign..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let year_end = sign + digits;
        if digits == 0 || !(4..=YEAR_CHARS).contains(&year_end) {
            return None;
        }
        let year_text = &text[..year_end];
        let written: i64 = year_text.parse().ok()?;
        let rest = &bytes[year_end..];
        if rest.len() < 6 || rest[0] != b'-' || rest[3] != b'-' {
            return None;
        }
        let month = two(&rest[1..3])?;
        let day = two(&rest[4..6])?;
        let rest = &text[year_end + 6..];
        let (rest, bc) = match rest.strip_prefix(" (BC)") {
            Some(rest) => (rest, true),
            None => (rest, false),
        };
        // DuckDB's BC year counts from 1 BC, unsigned; there's no year 0 BC.
        let year = if bc {
            if sign == 1 || written < 1 {
                return None;
            }
            1 - written
        } else {
            written
        };
        #[cfg(test)]
        let unchecked = control == DateControl::UncheckedDay;
        #[cfg(not(test))]
        let unchecked = false;
        let last = if unchecked {
            31
        } else {
            days_in_month(year, month)
        };
        if !(1..=12).contains(&month) || day < 1 || day > last {
            return None;
        }
        let mut read = Self {
            year_text,
            year,
            month,
            day,
            hour: "00",
            minute: "00",
            second: None,
            fraction: "",
            zone: "",
            bc,
        };
        if !timestamp {
            return rest.is_empty().then_some(read);
        }
        read.time(rest)?;
        Some(read)
    }

    /// A timestamp's time and zone, `rest` after its date.
    fn time(&mut self, rest: &'a str) -> Option<()> {
        let bytes = rest.as_bytes();
        if bytes.len() < 6 || !matches!(bytes[0], b' ' | b'T') || bytes[3] != b':' {
            return None;
        }
        if two(&bytes[1..3])? > 23 || two(&bytes[4..6])? > 59 {
            return None;
        }
        self.hour = &rest[1..3];
        self.minute = &rest[4..6];
        let mut at = 6;
        if bytes.get(at) == Some(&b':') {
            let second = bytes.get(at + 1..at + 3)?;
            if two(second)? > 59 {
                return None;
            }
            self.second = Some(&rest[at + 1..at + 3]);
            at += 3;
            if bytes.get(at) == Some(&b'.') {
                let digits = bytes[at + 1..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                if !(1..=9).contains(&digits) {
                    return None;
                }
                self.fraction = &rest[at + 1..at + 1 + digits];
                at += 1 + digits;
            }
        }
        let zone = &rest[at..];
        zone_reads(zone).then_some(())?;
        self.zone = zone;
        Some(())
    }

    /// Its text at `form`, and whether it's the period's start.
    fn shown(&self, form: DateFormat, #[cfg(test)] control: DateControl) -> ShownDate {
        #[cfg(test)]
        let repadded = {
            let written: i64 = self.year_text.parse().expect("read");
            let sign = if written < 0 { "-" } else { "" };
            format!("{sign}{:04}", written.abs())
        };
        #[cfg(test)]
        let year_text: &str = if control == DateControl::YearRepadded {
            &repadded
        } else {
            self.year_text
        };
        #[cfg(not(test))]
        let year_text = self.year_text;
        let (month, day) = (self.month, self.day);
        let second = self.second.unwrap_or("00");
        let fraction_zero = self.fraction.bytes().all(|b| b == b'0');
        let seconds_zero = second == "00" && fraction_zero;
        let time_zero = self.hour == "00" && self.minute == "00" && seconds_zero;
        // Whether ` (BC)` follows: a BC date's, unless its week-year is AD.
        let mut in_bc = self.bc;
        let mut text = match form {
            DateFormat::Year => year_text.to_string(),
            DateFormat::Quarter => {
                #[cfg(test)]
                let quarter = if control == DateControl::QuarterFromDay {
                    ((self.ordinal() - 1) / 91 + 1).min(4)
                } else {
                    (month - 1) / 3 + 1
                };
                #[cfg(not(test))]
                let quarter = (month - 1) / 3 + 1;
                format!("{year_text} Q{quarter}")
            }
            DateFormat::Month => format!("{year_text}-{month:02}"),
            DateFormat::Week => {
                let (week_year, week) = self.iso_week(
                    #[cfg(test)]
                    control,
                );
                let (week_year, bc) = self.week_year_text(week_year, year_text);
                in_bc = bc;
                format!("{week_year}-W{week:02}")
            }
            DateFormat::Day => format!("{year_text}-{month:02}-{day:02}"),
            // A ` (BC)` between the date and the time, as DuckDB writes it.
            DateFormat::Minute => format!(
                "{year_text}-{month:02}-{day:02}{} {}:{}",
                self.bc_suffix(),
                self.hour,
                self.minute
            ),
            DateFormat::Second => format!(
                "{year_text}-{month:02}-{day:02}{} {}:{}:{second}",
                self.bc_suffix(),
                self.hour,
                self.minute
            ),
        };
        #[cfg(test)]
        let keeps_zone = form.keeps_zone() && control != DateControl::ZoneDropped;
        #[cfg(not(test))]
        let keeps_zone = form.keeps_zone();
        if keeps_zone {
            text.push_str(self.zone);
        }
        // After the period, unless the time carried it (Minute, Second).
        if in_bc && !form.keeps_zone() {
            text.push_str(" (BC)");
        }
        let start = match form {
            DateFormat::Year => month == 1 && day == 1 && time_zero,
            DateFormat::Quarter => month % 3 == 1 && day == 1 && time_zero,
            DateFormat::Month => day == 1 && time_zero,
            DateFormat::Week => self.weekday() == 1 && time_zero,
            DateFormat::Day => time_zero,
            DateFormat::Minute => seconds_zero,
            DateFormat::Second => fraction_zero,
        };
        #[cfg(test)]
        let start = start && control != DateControl::TooltipOnStart;
        ShownDate { text, start }
    }

    /// The week-year's text, and whether ` (BC)` follows it: the year as
    /// written when it's the date's own, else written as the source writes
    /// a year (four digits after any sign, astronomical), or counted BC from a BC date while
    /// it's before AD 1.
    fn week_year_text(&self, week_year: i64, year_text: &str) -> (String, bool) {
        if week_year == self.year {
            return (year_text.to_string(), self.bc);
        }
        if self.bc && week_year < 1 {
            return (format!("{:04}", 1 - week_year), true);
        }
        // Four digits after any sign, as `{:04}` writes a positive year
        // (`{:04}` counts a `-` in its width: -45 would be `-045`).
        let sign = if week_year < 0 { "-" } else { "" };
        (format!("{sign}{:04}", week_year.unsigned_abs()), false)
    }

    /// ` (BC)` for a BC date, else nothing.
    fn bc_suffix(&self) -> &'static str {
        if self.bc { " (BC)" } else { "" }
    }

    /// Its day of the year, 1 for January 1.
    fn ordinal(&self) -> u32 {
        (days_from_civil(self.year, self.month, self.day) - days_from_civil(self.year, 1, 1) + 1)
            as u32
    }

    /// Its ISO weekday, 1 for Monday to 7 for Sunday.
    fn weekday(&self) -> u32 {
        weekday(days_from_civil(self.year, self.month, self.day))
    }

    /// Its ISO week-year (astronomical) and week.
    fn iso_week(&self, #[cfg(test)] control: DateControl) -> (i64, u32) {
        let week = (self.ordinal() as i64 - self.weekday() as i64 + 10) / 7;
        #[cfg(test)]
        if control == DateControl::WeekByCalendarYear {
            return (self.year, week.clamp(1, 53) as u32);
        }
        if week < 1 {
            (self.year - 1, weeks_in_year(self.year - 1))
        } else if week as u32 > weeks_in_year(self.year) {
            (self.year + 1, 1)
        } else {
            (self.year, week as u32)
        }
    }
}

/// Two ASCII digits' value.
fn two(bytes: &[u8]) -> Option<u32> {
    match bytes {
        [a, b] if a.is_ascii_digit() && b.is_ascii_digit() => {
            Some(u32::from(a - b'0') * 10 + u32::from(b - b'0'))
        }
        _ => None,
    }
}

/// A zone the reading takes: none, ` UTC`, `Z`, `±HH`, `±HHMM`, `±HH:MM`
/// (hours to 23, minutes to 59).
fn zone_reads(zone: &str) -> bool {
    let bytes = zone.as_bytes();
    match bytes {
        [] | b" UTC" | b"Z" => true,
        [b'+' | b'-', rest @ ..] => {
            let hours = |hh: &[u8]| two(hh).is_some_and(|h| h <= 23);
            let minutes = |mm: &[u8]| two(mm).is_some_and(|m| m <= 59);
            match rest {
                [h1, h2] => hours(&[*h1, *h2]),
                [h1, h2, m1, m2] => hours(&[*h1, *h2]) && minutes(&[*m1, *m2]),
                [h1, h2, b':', m1, m2] => hours(&[*h1, *h2]) && minutes(&[*m1, *m2]),
                _ => false,
            }
        }
        _ => false,
    }
}

/// A leap year, astronomical.
fn leap(year: i64) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

/// `month`'s days in `year` (proleptic Gregorian, astronomical); 0 for a
/// month that isn't one.
fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days from 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month = i64::from(month);
    let day_of_year =
        (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The ISO weekday of a day from 1970-01-01 (a Thursday): 1 for Monday.
fn weekday(days: i64) -> u32 {
    (days + 3).rem_euclid(7) as u32 + 1
}

/// ISO weeks in `year`: 53 when it starts on a Thursday, or on a Wednesday
/// in a leap year.
fn weeks_in_year(year: i64) -> u32 {
    let first = weekday(days_from_civil(year, 1, 1));
    if first == 4 || (first == 3 && leap(year)) {
        53
    } else {
        52
    }
}

/// The date fixture's negative controls (tests only): each must fail
/// `cells.json`'s `dates` cases.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum DateControl {
    #[default]
    None,
    /// A day read up to 31 in any month (`2025-02-30` read).
    UncheckedDay,
    /// The quarter by the day of the year over 91-day spans.
    QuarterFromDay,
    /// The week counted in the calendar year, not the ISO week-year.
    WeekByCalendarYear,
    /// The tooltip opened on a period's start too.
    TooltipOnStart,
    /// The year re-padded to four digits after its sign (`-0044`).
    YearRepadded,
    /// The zone dropped at Minute and Second.
    ZoneDropped,
}

#[cfg(test)]
mod tests {
    use super::{ColumnDate, DateFormat, days_from_civil, weekday, weeks_in_year};
    use crate::ColumnKind;

    #[test]
    fn the_forms_a_kind_takes() {
        assert_eq!(DateFormat::ALL.len(), 7);
        for (index, form) in DateFormat::ALL.into_iter().enumerate() {
            assert_eq!(form.index(), index);
        }
        assert_eq!(
            DateFormat::for_kind(ColumnKind::Date),
            [
                DateFormat::Year,
                DateFormat::Quarter,
                DateFormat::Month,
                DateFormat::Week
            ]
        );
        assert_eq!(DateFormat::for_kind(ColumnKind::Timestamp), DateFormat::ALL);
        for kind in [
            ColumnKind::Text,
            ColumnKind::Float,
            ColumnKind::Boolean,
            ColumnKind::Decimal,
            ColumnKind::Integer { max_chars: 4 },
        ] {
            assert!(DateFormat::for_kind(kind).is_empty(), "{kind:?}");
            assert_eq!(ColumnDate::new(DateFormat::Year, kind), None);
        }
        assert_eq!(ColumnDate::new(DateFormat::Day, ColumnKind::Date), None);
        // Each example is the form of 2025-03-14 09:30:15.
        let column = |form| ColumnDate::new(form, ColumnKind::Timestamp).expect("taken");
        for form in DateFormat::ALL {
            let shown = column(form)
                .show_text("2025-03-14 09:30:15")
                .expect("reads");
            assert_eq!(shown.text, form.example(), "{}", form.label());
        }
    }

    #[test]
    fn a_negative_week_year_is_four_digits() {
        // -0044-01-01 is a Sunday: its ISO week is the year before's last,
        // whose year isn't the date's, so it's written at four digits after
        // its sign (`{:04}` would write `-045`).
        let column = ColumnDate::new(DateFormat::Week, ColumnKind::Date).expect("taken");
        let shown = column.show_text("-0044-01-01").expect("reads");
        assert_eq!(weekday(days_from_civil(-44, 1, 1)), 7);
        assert_eq!(shown.text, format!("-0045-W{}", weeks_in_year(-45)));
        // The date's own week-year is copied as written.
        assert_eq!(
            column.show_text("-044-03-15").expect("reads").text,
            "-044-W11"
        );
    }

    #[test]
    fn the_calendar() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(weekday(days_from_civil(2025, 3, 14)), 5);
        assert_eq!(weekday(days_from_civil(2024, 12, 30)), 1);
        assert_eq!(weeks_in_year(2020), 53);
        assert_eq!(weeks_in_year(2015), 53);
        assert_eq!(weeks_in_year(2025), 52);
    }
}
