//! Times without a clock or a time zone: milliseconds since 1970-01-01, the proleptic Gregorian
//! calendar, `dateFormat` (day.js tokens), durations and `axisFormat` (d3's directives).

use std::fmt::Write;

pub const SECOND: i64 = 1000;
pub const MINUTE: i64 = 60 * SECOND;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;
pub const WEEK: i64 = 7 * DAY;

/// The years a date may have.
const YEARS: std::ops::RangeInclusive<i64> = 0..=9999;

/// The year of a date whose format has none: it starts on a Saturday, as good as any.
const NO_YEAR: i64 = 2000;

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

pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Days from 1970-01-01 to a date (Howard Hinnant's algorithm).
pub fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month = (month + 9) % 12;
    let of_year = (153 * month + 2) / 5 + day - 1;
    let day_of_era = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month and day that are `days` after 1970-01-01.
pub fn civil(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let of_year = day_of_era - (365 * of_era + of_era / 4 - of_era / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (of_era + era * 400 + i64::from(month <= 2), month, day)
}

pub fn month_length(year: i64, month: i64) -> i64 {
    let (next_year, next) = if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    days(next_year, next, 1) - days(year, month, 1)
}

/// The day of the week, 0 for Sunday, of the day `days`.
pub fn weekday(days: i64) -> usize {
    (days + 4).rem_euclid(7) as usize
}

/// `time` if its year is one that dates may have.
pub fn checked(time: i64) -> Option<i64> {
    YEARS
        .contains(&civil(time.div_euclid(DAY)).0)
        .then_some(time)
}

/// The parts of a time of day and a date.
pub struct Parts {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub milli: i64,
}

pub fn parts(time: i64) -> Parts {
    let (year, month, day) = civil(time.div_euclid(DAY));
    let of_day = time.rem_euclid(DAY);
    Parts {
        year,
        month,
        day,
        hour: of_day / HOUR,
        minute: of_day % HOUR / MINUTE,
        second: of_day % MINUTE / SECOND,
        milli: of_day % SECOND,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// `YYYY`, `MM`, `Do`, ...
    Field(&'static str),
    Literal(String),
}

/// A `dateFormat`.
#[derive(Debug, Clone)]
pub struct Format {
    tokens: Vec<Token>,
}

/// Longest first, so that the first that fits is the one meant.
const FIELDS: [&str; 25] = [
    "YYYY", "MMMM", "MMM", "SSS", "YY", "MM", "DD", "Do", "HH", "hh", "mm", "ss", "SS", "ZZ", "M",
    "D", "H", "h", "m", "s", "S", "A", "a", "X", "x",
];

impl Format {
    pub fn new(text: &str) -> Self {
        let mut tokens = Vec::new();
        let mut rest = text;
        let mut literal = String::new();
        while let Some(c) = rest.chars().next() {
            if let Some((inside, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
                literal.push_str(inside);
                rest = after;
            } else if let Some(field) = FIELDS.iter().find(|field| rest.starts_with(**field)) {
                if !literal.is_empty() {
                    tokens.push(Token::Literal(std::mem::take(&mut literal)));
                }
                tokens.push(Token::Field(field));
                rest = &rest[field.len()..];
            } else {
                literal.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        if !literal.is_empty() {
            tokens.push(Token::Literal(literal));
        }
        Self { tokens }
    }

    fn has(&self, start: &[char]) -> bool {
        self.tokens
            .iter()
            .any(|token| matches!(token, Token::Field(field) if field.starts_with(start)))
    }

    /// Whether dates say their year, and so which day of the week they are.
    pub fn has_year(&self) -> bool {
        self.has(&['Y', 'X', 'x'])
    }

    /// Whether dates say a day, and not only a time.
    pub fn has_date(&self) -> bool {
        self.has(&['Y', 'M', 'D', 'X', 'x'])
    }

    /// The time `text` names, when all of it is written as the format says.
    pub fn parse(&self, text: &str) -> Option<i64> {
        let mut rest = text;
        let (mut year, mut month, mut day) = (None, None, None);
        let (mut hour, mut minute, mut second, mut milli) = (0, 0, 0, 0);
        let mut afternoon = None;
        let mut offset = 0;
        let mut stamp = None;
        for token in &self.tokens {
            let field = match token {
                Token::Literal(literal) => {
                    rest = rest.strip_prefix(literal.as_str())?;
                    continue;
                }
                Token::Field(field) => *field,
            };
            match field {
                "YYYY" => year = Some(number(&mut rest, 4, 4)?),
                "YY" => {
                    let short = number(&mut rest, 2, 2)?;
                    year = Some(short + if short > 68 { 1900 } else { 2000 });
                }
                "M" => month = Some(number(&mut rest, 1, 2)?),
                "MM" => month = Some(number(&mut rest, 2, 2)?),
                "MMM" | "MMMM" => month = Some(month_name(&mut rest, field.len() == 4)?),
                "D" => day = Some(number(&mut rest, 1, 2)?),
                "DD" => day = Some(number(&mut rest, 2, 2)?),
                "Do" => {
                    day = Some(number(&mut rest, 1, 2)?);
                    rest = ["st", "nd", "rd", "th"]
                        .iter()
                        .find_map(|end| rest.strip_prefix(end))?;
                }
                "H" | "h" => hour = number(&mut rest, 1, 2)?,
                "HH" | "hh" => hour = number(&mut rest, 2, 2)?,
                "m" => minute = number(&mut rest, 1, 2)?,
                "mm" => minute = number(&mut rest, 2, 2)?,
                "s" => second = number(&mut rest, 1, 2)?,
                "ss" => second = number(&mut rest, 2, 2)?,
                "S" => milli = number(&mut rest, 1, 1)? * 100,
                "SS" => milli = number(&mut rest, 2, 2)? * 10,
                "SSS" => milli = number(&mut rest, 3, 3)?,
                "A" | "a" => {
                    let half = rest.get(..2)?.to_ascii_lowercase();
                    afternoon = Some(match half.as_str() {
                        "am" => false,
                        "pm" => true,
                        _ => return None,
                    });
                    rest = &rest[2..];
                }
                "ZZ" => offset = zone(&mut rest)?,
                "X" | "x" => stamp = Some(timestamp(&mut rest, field == "X")?),
                _ => return None,
            }
        }
        if !rest.is_empty() {
            return None;
        }
        if let Some(stamp) = stamp {
            return checked(stamp);
        }
        if let Some(afternoon) = afternoon {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + if afternoon { 12 } else { 0 };
        }
        let year = year.unwrap_or(NO_YEAR);
        let month = month.unwrap_or(1);
        let day = day.unwrap_or(1);
        let valid = (1..=12).contains(&month)
            && (1..=month_length(year, month)).contains(&day)
            && hour < 24
            && minute < 60
            && second < 60;
        valid.then(|| {
            days(year, month, day) * DAY + hour * HOUR + minute * MINUTE + second * SECOND + milli
                - offset
        })
    }
}

/// Takes `least` to `most` digits.
fn number(rest: &mut &str, least: usize, most: usize) -> Option<i64> {
    let digits = rest
        .bytes()
        .take(most)
        .take_while(u8::is_ascii_digit)
        .count();
    if digits < least {
        return None;
    }
    let value = rest[..digits].parse().ok()?;
    *rest = &rest[digits..];
    Some(value)
}

fn month_name(rest: &mut &str, full: bool) -> Option<i64> {
    let found = MONTHS.iter().enumerate().find_map(|(at, name)| {
        let name = if full { name } else { &name[..3] };
        rest.get(..name.len())
            .filter(|start| start.eq_ignore_ascii_case(name))
            .map(|_| (at, name.len()))
    })?;
    *rest = &rest[found.1..];
    Some(found.0 as i64 + 1)
}

/// `Z`, `+01:00` or `-0530`, in milliseconds east of Greenwich.
fn zone(rest: &mut &str) -> Option<i64> {
    if let Some(after) = rest.strip_prefix('Z') {
        *rest = after;
        return Some(0);
    }
    let sign = match rest.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    *rest = &rest[1..];
    let hours = number(rest, 2, 2)?;
    *rest = rest.strip_prefix(':').unwrap_or(rest);
    let minutes = number(rest, 2, 2)?;
    Some(sign * (hours * HOUR + minutes * MINUTE))
}

/// A Unix time: seconds (with decimals) or milliseconds.
fn timestamp(rest: &mut &str, seconds: bool) -> Option<i64> {
    let negative = rest.starts_with('-');
    *rest = &rest[usize::from(negative)..];
    let mut value = number(rest, 1, 15)?;
    if seconds {
        value = value.checked_mul(SECOND)?;
        if let Some(after) = rest.strip_prefix('.') {
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            let mut fraction = after[..digits.min(3)].to_string();
            while fraction.len() < 3 {
                fraction.push('0');
            }
            value = value.checked_add(fraction.parse().ok()?)?;
            *rest = &after[digits..];
        }
    }
    Some(if negative { -value } else { value })
}

/// ISO 8601 as Mermaid also reads it whatever the format: `2024-01-31`, with `10:30`,
/// `10:30:15` or `10:30:15.250` after a space or a `T`.
pub fn iso(text: &str) -> Option<i64> {
    [
        "YYYY-MM-DD",
        "YYYY-MM-DD HH:mm",
        "YYYY-MM-DD[T]HH:mm",
        "YYYY-MM-DD HH:mm:ss",
        "YYYY-MM-DD[T]HH:mm:ss",
        "YYYY-MM-DD HH:mm:ss.SSS",
        "YYYY-MM-DD[T]HH:mm:ss.SSS",
    ]
    .iter()
    .find_map(|format| Format::new(format).parse(text))
}

/// A duration: `3d`, `1.5w`, `100ms`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Length {
    pub amount: f64,
    pub unit: &'static str,
}

/// The longest first: `ms` before `s` and `m`.
const UNITS: [&str; 8] = ["ms", "s", "m", "h", "d", "w", "M", "y"];

pub fn length(text: &str) -> Option<Length> {
    // Mermaid reads a bare 0 as no time at all
    if text == "0" {
        return Some(Length {
            amount: 0.0,
            unit: "d",
        });
    }
    let unit = UNITS.into_iter().find(|unit| text.ends_with(unit))?;
    let amount = &text[..text.len() - unit.len()];
    let plain = amount.starts_with(|c: char| c.is_ascii_digit())
        && amount.chars().all(|c| c.is_ascii_digit() || c == '.');
    let amount: f64 = amount.parse().ok().filter(|_| plain)?;
    Some(Length { amount, unit })
}

/// `time` and `length` later, when that is still a date.
pub fn add(time: i64, length: Length) -> Option<i64> {
    let fixed = |unit: i64| {
        let ms = (length.amount * unit as f64).round();
        (ms < 1e15).then_some(ms as i64)
    };
    let months = |per: f64| {
        let months = length.amount * per;
        if months >= 200_000.0 {
            return None;
        }
        let whole = months.floor() as i64;
        let p = parts(time);
        let index = p.year * 12 + p.month - 1 + whole;
        let (year, month) = (index.div_euclid(12), index.rem_euclid(12) + 1);
        let day = p.day.min(month_length(year, month));
        let later = days(year, month, day) * DAY + time.rem_euclid(DAY);
        Some(later + ((months - whole as f64) * 30.0 * DAY as f64).round() as i64)
    };
    let later = match length.unit {
        "M" => months(1.0)?,
        "y" => months(12.0)?,
        unit => {
            let unit = match unit {
                "ms" => 1,
                "s" => SECOND,
                "m" => MINUTE,
                "h" => HOUR,
                "d" => DAY,
                _ => WEEK,
            };
            time.checked_add(fixed(unit)?)?
        }
    };
    checked(later)
}

/// `time` written as `format` says, with d3's directives (`%Y-%m-%d`).
pub fn write(time: i64, format: &str) -> String {
    let p = parts(time);
    let today = time.div_euclid(DAY);
    let new_year = days(p.year, 1, 1);
    let of_year = today - new_year;
    let week = |first: usize| {
        // the weeks that began with `first` since the year did
        let lead = (weekday(new_year) + 7 - first) % 7;
        (of_year + lead as i64 + 7) / 7 - i64::from(lead != 0)
    };
    let name = weekday(today);
    let month = MONTHS[(p.month - 1) as usize];
    let hour12 = (p.hour + 11) % 12 + 1;
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut c = chars.next();
        let pad = match c {
            Some('-') => Some(""),
            Some('_') => Some(" "),
            Some('0') => Some("0"),
            _ => None,
        };
        if pad.is_some() {
            c = chars.next();
        }
        let mut n = |value: i64, size: usize| {
            let pad = pad.unwrap_or(if c == Some('e') { " " } else { "0" });
            let digits = value.to_string();
            for _ in digits.len()..size {
                out.push_str(pad);
            }
            out.push_str(&digits);
        };
        match c {
            Some('Y') => n(p.year, 4),
            Some('y') => n(p.year % 100, 2),
            Some('m') => n(p.month, 2),
            Some('d' | 'e') => n(p.day, 2),
            Some('H') => n(p.hour, 2),
            Some('I') => n(hour12, 2),
            Some('M') => n(p.minute, 2),
            Some('S') => n(p.second, 2),
            Some('L') => n(p.milli, 3),
            Some('j') => n(of_year + 1, 3),
            Some('U') => n(week(0), 2),
            Some('W') => n(week(1), 2),
            Some('s') => n(time.div_euclid(SECOND), 1),
            Some('Q') => n(time, 1),
            Some('q') => n((p.month + 2) / 3, 1),
            Some('w') => n(name as i64, 1),
            Some('u') => n((name as i64 + 6) % 7 + 1, 1),
            Some('a') => out.push_str(&WEEKDAYS[name][..3]),
            Some('A') => out.push_str(WEEKDAYS[name]),
            Some('b') => out.push_str(&month[..3]),
            Some('B') => out.push_str(month),
            Some('p') => out.push_str(if p.hour < 12 { "AM" } else { "PM" }),
            Some('x') => {
                let _ = write!(out, "{}/{}/{}", p.month, p.day, p.year);
            }
            Some('X') => {
                let half = if p.hour < 12 { "AM" } else { "PM" };
                let _ = write!(out, "{hour12}:{:02}:{:02} {half}", p.minute, p.second);
            }
            Some(other) => out.push(other),
            None => out.push('%'),
        }
    }
    out.retain(|c| !c.is_control());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(format: &str, text: &str) -> Option<String> {
        Format::new(format)
            .parse(text)
            .map(|t| write(t, "%Y-%m-%d %H:%M:%S.%L"))
    }

    #[test]
    fn days_and_dates() {
        for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (1, 1, 1), (9999, 12, 31)] {
            assert_eq!(civil(days(y, m, d)), (y, m, d));
        }
        assert_eq!(days(1970, 1, 2), 1);
        assert_eq!(WEEKDAYS[weekday(days(2024, 1, 6))], "Saturday");
    }

    #[test]
    fn formats_are_read_strictly() {
        assert_eq!(
            at("DD/MM/YY h:mm a", "05/03/24 1:07 pm").unwrap(),
            "2024-03-05 13:07:00.000"
        );
        assert_eq!(
            at("MMM Do, YYYY", "feb 3rd, 2024").unwrap(),
            "2024-02-03 00:00:00.000"
        );
        assert_eq!(at("X", "71.5").unwrap(), "1970-01-01 00:01:11.500");
        assert_eq!(at("HH:mm", "17:49").unwrap(), "2000-01-01 17:49:00.000");
        assert_eq!(at("YYYY-MM-DD", "2019-09-1"), None);
        assert_eq!(at("YYYY-MM-DD", "2023-02-29"), None);
        assert_eq!(at("YYYY-MM-DD", "999999-01-01"), None);
    }

    #[test]
    fn lengths_and_directives() {
        let start = Format::new("YYYY-MM-DD").parse("2024-01-31").unwrap();
        let later = |text| write(add(start, length(text).unwrap()).unwrap(), "%b %e %a %j");
        assert_eq!(later("1M"), "Feb 29 Thu 060");
        assert_eq!(later("1.5w"), "Feb 10 Sat 041");
        assert_eq!(length("3dX"), None);
        assert_eq!(length("d"), None);
        assert_eq!(add(start, length("99999999y").unwrap()), None);
        assert_eq!(write(start, "%U %W %-d/%-m %I%p %%"), "04 05 31/1 12AM %");
    }
}
