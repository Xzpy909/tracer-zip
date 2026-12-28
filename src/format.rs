//! How sizes, times and names are written.

use chrono::{DateTime, Local};
use std::cmp::Ordering;
use std::time::{Duration, SystemTime};

pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0 => "0 kB".into(),
        1..1_000_000 => format!("{} kB", (b / 1e3).round().max(1.0)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", b / 1e6),
        1_000_000_000..1_000_000_000_000 => format!("{:.2} GB", b / 1e9),
        _ => format!("{:.2} TB", b / 1e12),
    }
}

/// Free space, where nobody needs to know it that exactly.
pub fn free(bytes: u64) -> String {
    match bytes {
        10_000_000_000..1_000_000_000_000 => format!("{:.0} GB free", bytes as f64 / 1e9),
        _ => format!("{} free", size(bytes)),
    }
}

pub fn time(t: SystemTime) -> String {
    // Archives can have any time, also those that chrono cannot show.
    let is_possible = t
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_else(|e| e.duration())
        < Duration::from_secs(250_000_000_000);
    if !is_possible {
        return String::new();
    }
    DateTime::<Local>::from(t)
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

pub fn duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}h {}m", s / 3600, s / 60 % 60)
    } else if s >= 60 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{}s", s.max(1))
    }
}

pub fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// Compares names as people sort them: without upper and lower case, and `track 2` before
/// `track 10`.
pub fn compare(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    loop {
        let (Some(c), Some(d)) = (x.chars().next(), y.chars().next()) else {
            // The names can still differ in case.
            return x.len().cmp(&y.len()).then_with(|| a.cmp(b));
        };
        if c.is_ascii_digit() && d.is_ascii_digit() {
            let (n, m) = (number(&mut x), number(&mut y));
            let order = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
            if order.is_ne() {
                return order;
            }
            continue;
        }
        let order = c.to_lowercase().cmp(d.to_lowercase());
        if order.is_ne() {
            return order;
        }
        x = &x[c.len_utf8()..];
        y = &y[d.len_utf8()..];
    }
}

/// Takes the digits at the start away, and returns them without zeros in front.
fn number<'a>(text: &mut &'a str) -> &'a str {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    *text = rest;
    digits.trim_start_matches('0')
}

/// A day such as "3 December", or "today".
pub fn day(day: chrono::NaiveDate) -> String {
    let today = chrono::Local::now().date_naive();
    if day == today {
        "today".into()
    } else if today.pred_opt() == Some(day) {
        "yesterday".into()
    } else {
        day.format("%-d %B %Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 kB");
        assert_eq!(size(12), "1 kB");
        assert_eq!(size(12_400), "12 kB");
        assert_eq!(size(8_412_000), "8.4 MB");
        assert_eq!(size(1_380_000_000_000), "1.38 TB");
        assert_eq!(free(212_300_000_000), "212 GB free");
    }

    #[test]
    fn durations() {
        assert_eq!(duration(Duration::from_millis(300)), "1s");
        assert_eq!(duration(Duration::from_secs(62)), "1m 2s");
        assert_eq!(duration(Duration::from_secs(3660)), "1h 1m");
    }

    #[test]
    fn strange_times() {
        let far = SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(900_000_000_000));
        assert_eq!(far.map(time).unwrap_or_default(), "");
        assert_eq!(time(SystemTime::UNIX_EPOCH).len(), 16);
    }

    #[test]
    fn natural_order() {
        let mut names = ["b", "Track 10", "track 2", "track 02", "A", "a", "track"];
        names.sort_by(|a, b| compare(a, b));
        assert_eq!(
            names,
            ["A", "a", "b", "track", "track 02", "track 2", "Track 10"]
        );
    }
}
