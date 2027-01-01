//! A cell as its kind and its value: `calamine` says "a number" and the
//! format's code, and what the two come to is here (a date, a time, a
//! length, digits with zeros in front). Right is the value the cell stores
//! with the kind its format gives it (`docs/DECISIONS.md`, "Scope",
//! 2026-12-30, "What Excel files' two ways are judged by…").
//!
//! **A value is written once, as it reads in a column of text,** which every
//! type its column may have reads back whole ([`Value::write`]). The app
//! writes an earlier table's value the same way when its column turns to
//! text (`crate/src/xlsx.rs`, `cell_text_sql`), so the two spellings are one:
//! DuckDB's own, but for a whole number's `.0` and a midnight's time.

use std::fmt::Write as _;

use calamine::DataRef;

/// What a cell holds, with the kind its format gives it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    /// Text, and what no type holds: 29 February 1900, a date that isn't one.
    Text(String),
    Number(f64),
    /// A number its format shows with zeros in front: as shown, and the
    /// number it is, which a column read as numbers takes.
    Zeros(String, f64),
    Bool(bool),
    Error(String),
    Date(String),
    Stamp(String),
    Time(String),
    /// A length of time, in hours however many.
    Length(String),
}

/// The largest whole number a double holds with every one before it.
const WHOLE: f64 = 9_007_199_254_740_992.0;

impl Value {
    /// Its kind's letter, which the app types a column by
    /// (`crate/src/xlsx.rs`, `Kinds`).
    pub fn letter(&self) -> char {
        match self {
            Self::Empty => ' ',
            Self::Text(_) => 't',
            Self::Number(n) if n.fract() == 0.0 && n.abs() <= WHOLE => 'i',
            Self::Number(_) => 'n',
            Self::Zeros(..) => 'z',
            Self::Bool(_) => 'b',
            Self::Error(_) => 'e',
            Self::Date(_) => 'd',
            Self::Stamp(_) => 's',
            Self::Time(_) => 'h',
            Self::Length(_) => 'l',
        }
    }

    /// Whether it holds anything to see: not an empty text.
    pub fn filled(&self) -> bool {
        !matches!(self, Self::Empty) && *self != Self::Text(String::new())
    }

    /// Its text, onto `out`.
    pub fn write(&self, out: &mut String) {
        match self {
            Self::Empty => {}
            Self::Number(n) => write_number(*n, out),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Stamp(s) => out.push_str(s.strip_suffix(" 00:00:00").unwrap_or(s)),
            Self::Text(s)
            | Self::Zeros(s, _)
            | Self::Error(s)
            | Self::Date(s)
            | Self::Time(s)
            | Self::Length(s) => out.push_str(s),
        }
    }
}

/// `n` as DuckDB writes a double, without a whole number's `.0`: its
/// shortest digits, in full from 0.0001 to 10^16, else with an exponent of
/// two digits or more and its sign.
fn write_number(n: f64, out: &mut String) {
    if n == 0.0 {
        return out.push('0');
    }
    let short = format!("{n:e}");
    let (digits, exponent) = short.split_once('e').unwrap_or((&short, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let _ = if (-4..16).contains(&exponent) {
        write!(out, "{n}")
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        write!(out, "{digits}e{sign}{:02}", exponent.abs())
    };
}

/// What a number format makes of a number.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    AsNumber,
    /// Its format is given by a number alone, with no code to read: `General`,
    /// or one of the date formats Excel keeps for Japanese, Chinese, and
    /// Korean (27 to 36, 50 to 58), which `calamine` tells by its number and
    /// marks on the cell ([`value`]).
    Unsaid,
    /// All zeros and literals (`00000`, `000-00-0000`): digits to fill.
    Zeros(Vec<Place>),
    When {
        date: bool,
        time: bool,
        length: bool,
    },
}

/// One character of a format of zeros and literals: a zero in quotes or after
/// a backslash is a literal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Digit,
    Literal(char),
}

/// Reads the first section of a format's code: its letters outside quotes,
/// escapes, and brackets. `General` has none that says anything.
pub fn shown(code: &str) -> Shown {
    let (mut date, mut time, mut month, mut length, mut other) =
        (false, false, false, false, false);
    let mut zeros = Vec::new();
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ';' => break,
            '"' => zeros.extend(chars.by_ref().take_while(|c| *c != '"').map(Place::Literal)),
            '\\' => zeros.extend(chars.next().map(Place::Literal)),
            '_' | '*' => {
                chars.next();
                other = true;
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                let lower = inside.to_ascii_lowercase();
                if !lower.is_empty() && lower.chars().all(|c| matches!(c, 'h' | 'm' | 's')) {
                    length = true;
                }
            }
            'y' | 'Y' | 'd' | 'D' => date = true,
            'h' | 'H' | 's' | 'S' => time = true,
            'm' | 'M' => month = true,
            '0' => zeros.push(Place::Digit),
            '-' | ' ' | '(' | ')' | '/' => zeros.push(Place::Literal(c)),
            _ => other = true,
        }
    }
    if date || time || month || length {
        let date = date || (month && !time && !length);
        return Shown::When { date, time, length };
    }
    if !other && zeros.iter().filter(|c| **c == Place::Digit).count() > 1 {
        return Shown::Zeros(zeros);
    }
    Shown::AsNumber
}

/// `n`'s digits in a format of zeros and literals, or nothing where the
/// format shows it whole or it isn't a whole number of digits.
fn padded(n: f64, format: &[Place]) -> Option<String> {
    if n < 0.0 || n.fract() != 0.0 || n >= 1e15 {
        return None;
    }
    let mut digits: Vec<char> = format!("{n:.0}").chars().collect();
    // The digits past the format's own go where its first one is.
    let first = format.iter().position(|place| *place == Place::Digit)?;
    let mut out = Vec::new();
    for (at, place) in format.iter().enumerate().rev() {
        match place {
            Place::Digit => out.push(digits.pop().unwrap_or('0')),
            Place::Literal(c) => out.push(*c),
        }
        if at == first {
            out.extend(digits.drain(..).rev());
        }
    }
    Some(out.iter().rev().collect())
}

/// One past the last day a sheet can hold, 9999-12-31, in the 1900 system.
const LAST_DAY: f64 = 2_958_466.0;
const DAY_MS: i64 = 86_400_000;

/// A serial number as a date, a time, or both. The 1900 system counts a
/// 29 February 1900 that never was, as day 60: its text, since it's what the
/// cell shows and no date.
fn when(serial: f64, date: bool, time: bool, length: bool, is_1904: bool) -> Value {
    let days = if is_1904 { serial + 1462.0 } else { serial };
    if serial < 0.0 || days >= LAST_DAY {
        return Value::Number(serial);
    }
    // To the millisecond, the most a serial number holds.
    let millis = (if length || !date { serial } else { days } * DAY_MS as f64).round() as i64;
    let (day, rest) = (millis.div_euclid(DAY_MS), millis.rem_euclid(DAY_MS));
    if length {
        return Value::Length(clock(millis));
    }
    // Day 1 as well: Numbers keeps a time of day as one on 1900-01-01.
    if time && !date && day <= 1 {
        return Value::Time(clock(rest));
    }
    // A time's format over a whole date: the cell holds both.
    let day = if is_1904 && !date { day + 1462 } else { day };
    // The last half millisecond of the last day rounds to one past it.
    if day as f64 >= LAST_DAY {
        return Value::Number(serial);
    }
    let whole = !time && rest == 0;
    let text = if whole {
        calendar(day)
    } else {
        format!("{} {}", calendar(day), clock(rest))
    };
    match (day, whole) {
        (60, _) => Value::Text(text),
        (_, true) => Value::Date(text),
        (_, false) => Value::Stamp(text),
    }
}

/// `millis` as hours, minutes, and seconds, its fraction with no zeros at its
/// end, as DuckDB writes one.
fn clock(millis: i64) -> String {
    let (seconds, fraction) = (millis / 1000, millis % 1000);
    let mut out = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );
    if fraction != 0 {
        let _ = write!(out, ".{fraction:03}");
        out.truncate(out.trim_end_matches('0').len());
    }
    out
}

/// Day `day` of the 1900 system.
fn calendar(day: i64) -> String {
    if day == 60 {
        return "1900-02-29".to_owned();
    }
    // Days from 0000-03-01 (Howard Hinnant's `civil_from_days`).
    let z = day + i64::from(day < 60) - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{:02}", doy - (153 * mp + 2) / 5 + 1)
}

/// A cell of type `d`, whose text is an ISO date, a time, or both, `format`
/// its number format's; its own text where it's none of them, or a day no
/// calendar has.
fn iso(text: &str, format: &Shown) -> Value {
    let bare = text.strip_suffix('Z').unwrap_or(text);
    let (day, time) = match bare.split_once('T') {
        Some((day, time)) => (Some(day), Some(time)),
        None if bare.contains(':') => (None, Some(bare)),
        None => (Some(bare), None),
    };
    let day = day.map(iso_day);
    let time = time.map(iso_time);
    match (day, time) {
        (Some(Some(day)), None) => Value::Date(day),
        (None, Some(Some(millis))) => Value::Time(clock(millis)),
        (Some(Some(day)), Some(Some(0))) if matches!(format, Shown::When { time: false, .. }) => {
            Value::Date(day)
        }
        (Some(Some(day)), Some(Some(millis))) => Value::Stamp(format!("{day} {}", clock(millis))),
        _ => Value::Text(text.to_owned()),
    }
}

/// `text` where it's `YYYY-MM-DD`, a day of the calendar.
fn iso_day(text: &str) -> Option<String> {
    let mut parts = text.split('-');
    let mut part = |digits: usize| -> Option<u32> {
        let part = parts.next()?;
        let whole = part.len() == digits && part.bytes().all(|b| b.is_ascii_digit());
        whole.then(|| part.parse().ok())?
    };
    let (year, month, day) = (part(4)?, part(2)?, part(2)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (parts.next().is_none() && year > 0 && (1..=days).contains(&day)).then(|| text.to_owned())
}

/// `HH:MM`, `HH:MM:SS`, or either with a fraction, in milliseconds.
fn iso_time(text: &str) -> Option<i64> {
    let digits = |part: &str| -> Option<i64> {
        let whole = part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
        whole.then(|| part.parse().ok())?
    };
    let mut parts = text.split(':');
    let (hours, minutes) = (digits(parts.next()?)?, digits(parts.next()?)?);
    let (seconds, fraction) = match parts.next() {
        None => (0, 0),
        Some(part) => {
            let (seconds, fraction) = part.split_once('.').unwrap_or((part, "0"));
            let whole = !fraction.is_empty() && fraction.bytes().all(|b| b.is_ascii_digit());
            let fraction: f64 = whole.then(|| format!("0.{fraction}").parse().ok())??;
            (digits(seconds)?, (fraction * 1000.0).round() as i64)
        }
    };
    let within = parts.next().is_none() && hours < 24 && minutes < 60 && seconds < 60;
    // A fraction that rounds up past the day is its last millisecond.
    within.then(|| (((hours * 60 + minutes) * 60 + seconds) * 1000 + fraction).min(DAY_MS - 1))
}

/// A cell as `calamine` read it, under its `format`.
pub fn value(cell: &DataRef<'_>, format: &Shown, is_1904: bool) -> Value {
    let number = |n: f64| match format {
        // No sheet stores one; a file that says so anyway keeps its word.
        _ if !n.is_finite() => Value::Text(n.to_string()),
        Shown::AsNumber | Shown::Unsaid => Value::Number(n),
        Shown::Zeros(zeros) => {
            padded(n, zeros).map_or(Value::Number(n), |shown| Value::Zeros(shown, n))
        }
        Shown::When { date, time, length } => when(n, *date, *time, *length, is_1904),
    };
    match cell {
        DataRef::Empty => Value::Empty,
        DataRef::Int(n) => number(*n as f64),
        DataRef::Float(n) => number(*n),
        // A date's format known by its number alone: under a day, a time.
        DataRef::DateTime(at) if *format == Shown::Unsaid && at.as_f64().is_finite() => {
            let n = at.as_f64();
            let time = (0.0..1.0).contains(&n);
            when(n, !time, time, false, is_1904)
        }
        DataRef::DateTime(at) => number(at.as_f64()),
        DataRef::String(text) => Value::Text(text.clone()),
        DataRef::SharedString(text) => Value::Text((*text).to_owned()),
        DataRef::Bool(b) => Value::Bool(*b),
        DataRef::Error(error) => Value::Error(error.to_string()),
        DataRef::DateTimeIso(text) => iso(text, format),
        DataRef::DurationIso(text) => Value::Text(text.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &Value) -> String {
        let mut out = String::new();
        value.write(&mut out);
        out
    }

    /// Each as DuckDB 2.0.1 writes the double, a whole number's `.0` gone.
    #[test]
    fn a_number_is_written_as_duckdb_writes_it() {
        for (n, said) in [
            (1200.0, "1200"),
            (-0.0, "0"),
            (0.1, "0.1"),
            (-12.25, "-12.25"),
            (1e15, "1000000000000000"),
            (9_999_999_999_999_998.0, "9999999999999998"),
            (1e16, "1e+16"),
            (123_456_789_012_345_680.0, "1.2345678901234568e+17"),
            (1e22, "1e+22"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1.5e-5, "1.5e-05"),
            (0.1 + 0.2, "0.30000000000000004"),
            (f64::MAX, "1.7976931348623157e+308"),
            (5e-324, "5e-324"),
        ] {
            assert_eq!(text(&Value::Number(n)), said);
        }
    }

    #[test]
    fn an_empty_text_is_nothing_to_see() {
        assert!(!Value::Empty.filled());
        assert!(!Value::Text(String::new()).filled());
        assert!(Value::Text(" ".into()).filled());
        assert!(Value::Number(0.0).filled());
    }

    #[test]
    fn a_whole_number_is_one_to_two_to_the_fifty_three() {
        let letter = |n: f64| Value::Number(n).letter();
        assert_eq!([letter(5.0), letter(-0.0), letter(WHOLE)], ['i', 'i', 'i']);
        assert_eq!([letter(5.5), letter(WHOLE + 2.0)], ['n', 'n']);
        assert_eq!([letter(-WHOLE), letter(-WHOLE - 2.0)], ['i', 'n']);
    }

    /// A format's code, and a number under it.
    #[test]
    fn a_formats_code_says_what_its_number_is() {
        let read = |n: f64, code: &str| value(&DataRef::Float(n), &shown(code), false);
        let date = |text: &str| Value::Date(text.into());
        let stamp = |text: &str| Value::Stamp(text.into());
        for code in [
            "yyyy-mm-dd",
            "[$-409]d\\-mmm;@",
            "m/d;@",
            "mmm-yy",
            "mmmm",
            "yyyy",
            // A Japanese era's: its `g` begins no `General`.
            "ggge\"年\"m\"月\"d\"日\"",
        ] {
            assert_eq!(read(46027.0, code), date("2026-01-05"), "{code}");
        }
        assert_eq!(
            read(46_027.573_611_111_11, "m/d/yy h:mm"),
            stamp("2026-01-05 13:46:00")
        );
        // A date's format over a time too: the cell holds both.
        assert_eq!(read(46027.5, "yyyy-mm-dd"), stamp("2026-01-05 12:00:00"));
        assert_eq!(read(46027.5, "h:mm"), stamp("2026-01-05 12:00:00"));
        assert_eq!(
            read(1.354_166_666_666_666_7, "h:mm"),
            Value::Time("08:30:00".into())
        );
        assert_eq!(read(0.0, "h:mm:ss"), Value::Time("00:00:00".into()));
        assert_eq!(
            read(0.5 + 0.5 / 86_400.0, "h:mm:ss.0"),
            Value::Time("12:00:00.5".into())
        );
        assert_eq!(
            read(1.270_833_333_333_333_3, "[h]:mm:ss"),
            Value::Length("30:30:00".into())
        );
        for code in [
            "General",
            "[$CHF] #,##0.00",
            "0\" days\"",
            "[Red]0.00;[Red]\\-0.00",
            "0.0\" hrs\"",
            // The room of a `d`, not a day.
            "0_d",
            "0",
            "0.00%",
            "_(\"$\"* #,##0.00_);_(\"$\"* \\(#,##0.00\\);_(\"$\"* \"-\"??_);_(@_)",
        ] {
            assert_eq!(read(46027.0, code), Value::Number(46027.0), "{code}");
        }
        assert_eq!(read(501.0, "00000"), Value::Zeros("00501".into(), 501.0));
        assert_eq!(
            read(123_456.0, "00000"),
            Value::Zeros("123456".into(), 123_456.0)
        );
        assert_eq!(
            read(12_345_678.0, "000\\-00\\-0000"),
            Value::Zeros("012-34-5678".into(), 12_345_678.0)
        );
        // A zero that is a literal is no digit's place, and the digits past
        // the format's go where its first one is.
        assert_eq!(read(123.0, "\"N0\"00"), Value::Zeros("N0123".into(), 123.0));
        assert_eq!(read(7.0, "\\000"), Value::Zeros("007".into(), 7.0));
        assert_eq!(read(5.0, "0\"0\""), Value::Number(5.0));
        assert_eq!(read(0.0, "00000"), Value::Zeros("00000".into(), 0.0));
        assert_eq!(
            read(12_345_678.0, "000-00-0000"),
            Value::Zeros("012-34-5678".into(), 12_345_678.0)
        );
        // The first section alone is read.
        assert_eq!(
            read(501.0, "00000;[Red]#"),
            Value::Zeros("00501".into(), 501.0)
        );
        assert_eq!(read(501.5, "00000"), Value::Number(501.5));
        assert_eq!(read(-501.0, "00000"), Value::Number(-501.0));
        assert_eq!(read(f64::NAN, "General").letter(), 't');
    }

    /// `m` is a month's with neither an hour nor a length beside it.
    #[test]
    fn a_formats_parts() {
        let when = |date, time, length| Shown::When { date, time, length };
        assert_eq!(shown("mmmm"), when(true, false, false));
        assert_eq!(shown("h:mm"), when(false, true, false));
        assert_eq!(shown("[h]:mm"), when(false, false, true));
        assert_eq!(shown("m/d/yy h:mm"), when(true, true, false));
    }

    #[test]
    fn the_edges_of_the_two_date_systems() {
        let day = |n: f64, is_1904: bool| {
            let format = shown("yyyy-mm-dd");
            value(&DataRef::Float(n), &format, is_1904)
        };
        for (n, said) in [
            (0.0, "1899-12-31"),
            (1.0, "1900-01-01"),
            (59.0, "1900-02-28"),
            (61.0, "1900-03-01"),
            // The last day of the calendar's 400 years, and a century's year
            // with no leap day.
            (36_585.0, "2000-02-29"),
            (36_586.0, "2000-03-01"),
            (73_109.0, "2100-02-28"),
            (73_110.0, "2100-03-01"),
            (2_958_465.0, "9999-12-31"),
        ] {
            assert_eq!(day(n, false), Value::Date(said.into()));
        }
        assert_eq!(day(60.0, false), Value::Text("1900-02-29".into()));
        assert_eq!(day(60.5, false), Value::Text("1900-02-29 12:00:00".into()));
        assert_eq!(day(-1.0, false), Value::Number(-1.0));
        assert_eq!(day(2_958_466.0, false), Value::Number(2_958_466.0));
        assert_eq!(
            day(2_958_465.999_999_999_9, false),
            Value::Number(2_958_465.999_999_999_9)
        );
        assert_eq!(day(0.0, true), Value::Date("1904-01-01".into()));
        assert_eq!(day(44565.0, true), Value::Date("2026-01-05".into()));
        assert_eq!(day(2_957_004.0, true), Value::Number(2_957_004.0));
        let noon = value(&DataRef::Float(0.5), &shown("h:mm"), true);
        assert_eq!(noon, Value::Time("12:00:00".into()));
        // A time's format over a day of the 1904 system.
        let both = value(&DataRef::Float(44565.5), &shown("h:mm"), true);
        assert_eq!(both, Value::Stamp("2026-01-05 12:00:00".into()));
        // Day 1 keeps its date when the format shows one; under a time's
        // format alone it is only a time of day.
        let first = value(&DataRef::Float(1.5), &shown("yyyy-mm-dd h:mm"), false);
        assert_eq!(first, Value::Stamp("1900-01-01 12:00:00".into()));
    }

    #[test]
    fn a_midnight_is_its_day_in_text_and_a_date_time_still() {
        let midnight = Value::Stamp("2026-01-05 00:00:00".into());
        assert_eq!(
            (midnight.letter(), text(&midnight)),
            ('s', "2026-01-05".into())
        );
        assert_eq!(text(&Value::Time("00:00:00".into())), "00:00:00");
    }

    #[test]
    fn an_iso_cell_is_a_date_a_time_or_its_text() {
        let read = |text: &str| {
            value(
                &DataRef::DateTimeIso(text.into()),
                &shown("yyyy-mm-dd"),
                false,
            )
        };
        assert_eq!(read("2026-01-05"), Value::Date("2026-01-05".into()));
        assert_eq!(
            read("2026-01-05T00:00:00"),
            Value::Date("2026-01-05".into())
        );
        assert_eq!(
            read("2026-01-05T13:46:00.500Z"),
            Value::Stamp("2026-01-05 13:46:00.5".into())
        );
        assert_eq!(read("13:46"), Value::Time("13:46:00".into()));
        assert_eq!(read("23:59:59.9999"), Value::Time("23:59:59.999".into()));
        assert_eq!(read("2024-02-29"), Value::Date("2024-02-29".into()));
        assert_eq!(read("2000-02-29"), Value::Date("2000-02-29".into()));
        // Midnight under a format that shows its time is a date and a time.
        assert_eq!(
            value(
                &DataRef::DateTimeIso("2026-01-05T00:00:00".into()),
                &shown("yyyy-mm-dd h:mm"),
                false
            ),
            Value::Stamp("2026-01-05 00:00:00".into())
        );
        for odd in [
            "2026-02-29",
            "1900-02-29",
            "2026-04-31",
            "12:60:00",
            "12:00:60",
            "2026-13-01",
            "0000-01-01",
            "24:00:00",
            "soon",
            "2026-1-5",
            "12:00:00.",
            "2026-01-05T9:00",
        ] {
            assert_eq!(read(odd), Value::Text(odd.into()));
        }
    }
}
