//! The day of a row in words: Today, Yesterday, or a short date.

use hushpen_store::history;

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const DAY_MS: i64 = 86_400_000;

/// The local day of a time in milliseconds, as a [`history::DayTotal::day`].
pub fn of(created_at: i64) -> i64 {
    let seconds = created_at.div_euclid(1000);
    (seconds + hushpen_platform::local_time::utc_offset_seconds(seconds)).div_euclid(86_400)
}

/// The day that is today, on the clock of this computer.
pub fn today() -> i64 {
    of(history::now_ms())
}

/// "Today", "Yesterday", "Monday" in the last week, "28 Jul", or "28 Jul 2024" in another year
/// than `today`.
pub fn name(day: i64, today: i64) -> String {
    match today - day {
        0 => return "Today".to_owned(),
        1 => return "Yesterday".to_owned(),
        // Day 0, 1 January 1970, was a Thursday.
        2..=6 => return WEEKDAYS[usize::try_from((day + 3).rem_euclid(7)).unwrap_or(0)].to_owned(),
        _ => {}
    }
    let (year, rest) = date(day);
    if date(today).0 == year {
        rest
    } else {
        format!("{rest} {year}")
    }
}

/// "Today, 09:15": the day of a row and its time.
pub fn with_time(created_at: i64, today: i64) -> String {
    let stamp = super::panel::when(created_at);
    format!("{}, {}", name(of(created_at), today), &stamp[11..])
}

/// The year, and the day and month such as "28 Jul".
fn date(day: i64) -> (String, String) {
    let stamp = hushpen_store::time::iso_seconds(u64::try_from(day * DAY_MS).unwrap_or(0));
    let month = stamp[5..7].parse::<usize>().map_or(0, |month| month - 1);
    let day = stamp[8..10].trim_start_matches('0');
    (stamp[..4].to_owned(), format!("{day} {}", MONTHS[month]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_named_the_way_a_person_says_it() {
        // 2025-06-01, a Sunday, is day 20,240.
        let today = 20_240;
        assert_eq!(name(today, today), "Today");
        assert_eq!(name(today - 1, today), "Yesterday");
        assert_eq!(name(today - 2, today), "Friday");
        assert_eq!(name(today - 6, today), "Monday");
        assert_eq!(name(today - 7, today), "25 May");
        assert_eq!(name(today - 31, today), "1 May");
        assert_eq!(name(today - 152, today), "31 Dec 2024");
    }
}
