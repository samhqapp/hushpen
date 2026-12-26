//! Reads the time out of a spoken reminder, in English. Only a clear time counts: a clock time
//! or a length of time from now. A day with no time, a date it cannot read, or two times give
//! `None`, and the reminder stays a note with a thing to do.
//!
//! Times are seconds since 1970 on the wall clock (UTC plus the offset of this computer), so
//! the module needs no time zone data.

const DAY: i64 = 86_400;

const NUMBERS: [&str; 20] = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];
const TENS: [(&str, i64); 4] = [("thirty", 30), ("forty", 40), ("fifty", 50), ("sixty", 60)];
const WEEKDAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];
/// Words that name a day this module does not work out, so no time in the text is trusted.
const UNREAD_DATES: [&str; 17] = [
    "january",
    "february",
    "march",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "week",
    "weeks",
    "month",
    "months",
    "year",
    "weekend",
];

/// The wall-clock time the reminder in `text` asks for, after `now`.
pub fn when(text: &str, now: i64) -> Option<i64> {
    let text = text
        .to_lowercase()
        .replace("a.m.", "am")
        .replace("p.m.", "pm");
    let words: Vec<&str> = text
        .split(|c: char| !(c.is_alphanumeric() || c == ':' || c == '\''))
        .filter(|word| !word.is_empty())
        .collect();
    if words.iter().any(|word| UNREAD_DATES.contains(word))
        || has_ordinal(&words)
        || has_may_date(&words)
    {
        return None;
    }
    let mut found = None;
    let mut i = 0;
    while i < words.len() {
        let hit = match words[i] {
            "in" => after(&words[i + 1..]).map(|(secs, used)| (Hit::After(secs), used)),
            "at" => clock(&words[i + 1..]).map(|(clock, used)| (Hit::At(clock), used)),
            _ => None,
        };
        match hit {
            Some((hit, used)) => {
                if found.replace(hit).is_some() {
                    return None;
                }
                i += used + 1;
            }
            None => i += 1,
        }
    }
    match found? {
        Hit::After(secs) => now.checked_add(secs),
        Hit::At(clock) => at(&words, clock, now),
    }
}

enum Hit {
    After(i64),
    At(Clock),
}

struct Clock {
    hour: i64,
    minute: i64,
    /// `am` or `pm` was said, or the hour is 0 or above 12.
    sure: bool,
}

/// `21st`, `the 3rd`: a day of a month.
fn has_ordinal(words: &[&str]) -> bool {
    words.iter().any(|word| {
        ["st", "nd", "rd", "th"].iter().any(|end| {
            word.strip_suffix(end)
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
    })
}

/// "May" can also be a name or a verb. Only treat it as a month in date phrases.
fn has_may_date(words: &[&str]) -> bool {
    words.windows(2).any(|pair| match pair {
        ["in" | "next" | "this", "may"] => true,
        ["may", day] | [day, "may"] => day.parse::<u32>().is_ok(),
        _ => false,
    })
}

/// A number as digits or words, up to 69, and how many words it took.
fn number(words: &[&str]) -> Option<(i64, usize)> {
    let word = *words.first()?;
    if let Ok(n) = word.parse::<i64>() {
        return Some((n, 1));
    }
    if let Some(at) = NUMBERS.iter().position(|n| *n == word) {
        let n = at as i64 + 1;
        return Some(match (n, words.get(1).and_then(|w| unit(w))) {
            (20, Some(unit)) => (n + unit, 2),
            _ => (n, 1),
        });
    }
    let (_, tens) = TENS.iter().find(|(name, _)| *name == word)?;
    Some(match words.get(1).and_then(|w| unit(w)) {
        Some(unit) => (tens + unit, 2),
        None => (*tens, 1),
    })
}

fn unit(word: &str) -> Option<i64> {
    NUMBERS[..9]
        .iter()
        .position(|n| *n == word)
        .map(|at| at as i64 + 1)
}

/// `in 20 minutes`, `in an hour`, `in half an hour`, `in two days`: seconds from now.
fn after(words: &[&str]) -> Option<(i64, usize)> {
    if words.starts_with(&["half", "an", "hour"]) {
        return Some((1800, 3));
    }
    let (n, used) = match *words.first()? {
        "a" | "an" => (1, 1),
        _ => number(words)?,
    };
    let each = match *words.get(used)? {
        "minute" | "minutes" | "min" | "mins" => 60,
        "hour" | "hours" => 3600,
        "day" | "days" => DAY,
        _ => return None,
    };
    (1..=1000).contains(&n).then(|| (n * each, used + 1))
}

/// The words after `at`: `9`, `9:30 pm`, `nine thirty`, `noon`, `7 o'clock`.
fn clock(words: &[&str]) -> Option<(Clock, usize)> {
    let sure = |hour, used| {
        Some((
            Clock {
                hour,
                minute: 0,
                sure: true,
            },
            used,
        ))
    };
    let first = *words.first()?;
    match first {
        "noon" | "midday" => return sure(12, 1),
        "midnight" => return sure(0, 1),
        _ => {}
    }
    // "5pm" and "9:30am" come as one word.
    let (bare, mut half) = match first.strip_suffix("pm") {
        Some(rest) if !rest.is_empty() => (rest, Some(true)),
        _ => match first.strip_suffix("am") {
            Some(rest) if !rest.is_empty() => (rest, Some(false)),
            _ => (first, None),
        },
    };
    let mut hour;
    let (mut minute, mut used) = (0, 1);
    if let Some((h, m)) = bare.split_once(':') {
        hour = h.parse().ok()?;
        minute = if m.len() == 2 {
            m.parse().ok()?
        } else {
            return None;
        };
    } else if let Ok(n) = bare.parse() {
        hour = n;
    } else {
        let (n, took) = number(&words[..1])?;
        hour = n;
        used = took;
        // "nine thirty", "nine forty five".
        if let Some((m, took)) = number(&words[used..])
            && (10..60).contains(&m)
        {
            minute = m;
            used += took;
        }
    }
    if words.get(used) == Some(&"o'clock") {
        used += 1;
    }
    if half.is_none() {
        half = match words.get(used) {
            Some(&"pm") => Some(true),
            Some(&"am") => Some(false),
            _ => None,
        };
        used += usize::from(half.is_some());
    }
    if hour > 23 || minute > 59 {
        return None;
    }
    // "at 9 percent" and "at 5 dollars" are not times.
    if half.is_none()
        && words.get(used).is_some_and(|next| {
            [
                "percent", "dollars", "euros", "km", "miles", "degrees", "people",
            ]
            .contains(next)
        })
    {
        return None;
    }
    let sure = half.is_some() || hour == 0 || hour > 12;
    if let Some(pm) = half {
        if hour == 0 || hour > 12 {
            return None;
        }
        hour = hour % 12 + if pm { 12 } else { 0 };
    }
    Some((Clock { hour, minute, sure }, used))
}

fn at(words: &[&str], mut clock: Clock, now: i64) -> Option<i64> {
    let today = now.div_euclid(DAY);
    let has = |word: &str| words.contains(&word);
    // Part of the day settles am or pm.
    let evening = has("tonight") || has("evening") || has("afternoon") || has("night");
    if !clock.sure && evening && clock.hour < 12 {
        clock.hour += 12;
        clock.sure = true;
    } else if !clock.sure && has("morning") {
        clock.sure = true;
    }
    // 1970-01-01 was a Thursday.
    let weekday = (today + 4).rem_euclid(7);
    let named = WEEKDAYS.iter().position(|day| has(day));
    let today_named = has("today") || has("tonight");
    if WEEKDAYS.iter().filter(|day| has(day)).count()
        + usize::from(has("tomorrow"))
        + usize::from(today_named)
        > 1
    {
        return None;
    }
    let day = if has("tomorrow") {
        Some(today + 1)
    } else if let Some(named) = named {
        let ahead = (named as i64 - weekday).rem_euclid(7);
        Some(today + ahead)
    } else if today_named {
        Some(today)
    } else {
        None
    };
    // Compare small offsets so even midnight at the limits of i64 cannot overflow.
    let now_in_day = now.rem_euclid(DAY);
    let on = |day: i64, hour: i64| (day - today) * DAY + hour * 3600 + clock.minute * 60;
    // With no am or pm, 1 to 6 mean the afternoon and 7 to 12 the hour as said.
    let usual = |hour: i64| match hour {
        1..=6 if !clock.sure => hour + 12,
        _ => hour,
    };
    let time = match day {
        Some(day) => {
            let mut time = on(day, usual(clock.hour));
            if time <= now_in_day && !clock.sure && clock.hour < 12 {
                time = on(day, clock.hour + 12);
            }
            if time <= now_in_day && named.is_some() {
                time += 7 * DAY;
            }
            (time > now_in_day).then_some(time)
        }
        None => {
            // The next time the clock reads it, in either half of the day when unsure.
            let hours = if clock.sure {
                vec![clock.hour]
            } else {
                vec![usual(clock.hour), (usual(clock.hour) + 12) % 24]
            };
            [today, today + 1]
                .into_iter()
                .flat_map(|day| hours.iter().map(move |&hour| (day, hour)))
                .map(|(day, hour)| on(day, hour))
                .filter(|&time| time > now_in_day)
                .min()
        }
    }?;
    now.checked_add(time - now_in_day)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Friday 2026-12-25 10:00 on the wall clock.
    const NOW: i64 = 20_812 * DAY + 10 * 3600;

    fn on(days: i64, hour: i64, minute: i64) -> Option<i64> {
        Some(20_812 * DAY + days * DAY + hour * 3600 + minute * 60)
    }

    #[test]
    fn clear_times_are_read() {
        for (text, time) in [
            (
                "remind me to call the dentist tomorrow at nine",
                on(1, 9, 0),
            ),
            ("Call Ana at 3 p.m.", on(0, 15, 0)),
            ("Call May at 3 p.m.", on(0, 15, 0)),
            ("send it at 5:30pm today", on(0, 17, 30)),
            ("at nine tonight take the bins out", on(0, 21, 0)),
            ("stand up in 20 minutes", on(0, 10, 20)),
            ("check the oven in half an hour", on(0, 10, 30)),
            ("renew it in two days", on(2, 10, 0)),
            ("on Monday at 10 send the report", on(3, 10, 0)),
            ("on Friday at 9 am pay rent", on(7, 9, 0)),
            ("lunch with Sam at noon", on(0, 12, 0)),
            ("water the plants at nine", on(0, 21, 0)),
            ("call mum at five", on(0, 17, 0)),
            ("stretch at eleven forty five", on(0, 11, 45)),
        ] {
            assert_eq!(when(text, NOW), time, "{text}");
        }
    }

    #[test]
    fn out_of_range_reminders_do_not_overflow() {
        assert_eq!(when("in 9223372036854775807 days", NOW), None);
        assert_eq!(when("in 1001 days", NOW), None);
        assert_eq!(when("in 1000 days", NOW), on(1000, 10, 0));
        assert_eq!(when("in a minute", i64::MAX), None);
        assert_eq!(when("at noon", i64::MAX), None);
        assert_eq!(when("in a minute", i64::MAX - 60), Some(i64::MAX));
        let noon = i64::MIN + DAY - i64::MIN.rem_euclid(DAY) + 12 * 3600;
        assert_eq!(when("tomorrow at noon", i64::MIN), Some(noon));
    }

    #[test]
    fn unclear_times_stay_notes() {
        for text in [
            "call the dentist tomorrow",
            "pay rent on Friday",
            "meet at the station",
            "call on March 3 at 9",
            "call on May 3 at 9",
            "call on 3 May at 9",
            "renew in May at noon",
            "submit it on the 21st at 9",
            "call at 9 and at 10",
            "next week at 9",
            "sales are up at 9 percent",
            "tomorrow or Monday at 9",
            "today or tomorrow at 9",
        ] {
            assert_eq!(when(text, NOW), None, "{text}");
        }
    }
}
