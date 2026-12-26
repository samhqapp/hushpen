//! Numbers as misaki reads them: its `get_number` over the English words of `num2words`
//! (cardinals without `and`, ordinals, years as `nineteen ninety-nine`, decimals digit by digit,
//! money with its unit).

use crate::g2p::lexicon::{CURRENCIES, Lexicon};

const ONES: [&str; 20] = [
    "zero",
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
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const SCALES: [(u128, &str); 6] = [
    (1_000_000_000_000_000_000, "quintillion"),
    (1_000_000_000_000_000, "quadrillion"),
    (1_000_000_000_000, "trillion"),
    (1_000_000_000, "billion"),
    (1_000_000, "million"),
    (1_000, "thousand"),
];
const ORDINALS: [&str; 4] = ["st", "nd", "rd", "th"];
/// num2words' ordinals of the words that do not just take `th`.
const ORDS: [(&str, &str); 12] = [
    ("one", "first"),
    ("two", "second"),
    ("three", "third"),
    ("four", "fourth"),
    ("five", "fifth"),
    ("six", "sixth"),
    ("seven", "seventh"),
    ("eight", "eighth"),
    ("nine", "ninth"),
    ("ten", "tenth"),
    ("eleven", "eleventh"),
    ("twelve", "twelfth"),
];

fn below_thousand(n: u128, words: &mut Vec<String>) {
    if n >= 100 {
        words.push(ONES[(n / 100) as usize].to_owned());
        words.push("hundred".to_owned());
    }
    match n % 100 {
        0 if n >= 100 => {}
        rest @ 0..=19 => words.push(ONES[rest as usize].to_owned()),
        rest => {
            words.push(TENS[(rest / 10) as usize].to_owned());
            if rest % 10 != 0 {
                words.push(ONES[(rest % 10) as usize].to_owned());
            }
        }
    }
}

/// num2words' cardinal as words, its `and` left out as misaki leaves it out.
pub(crate) fn cardinal(n: u128) -> Vec<String> {
    // Past the last scale there is no word for the number, so its digits are read.
    if n / SCALES[0].0 >= 1_000 {
        let digits = n.to_string();
        return digits
            .bytes()
            .map(|digit| ONES[usize::from(digit - b'0')].to_owned())
            .collect();
    }
    let mut words = Vec::new();
    let mut rest = n;
    for (scale, name) in SCALES {
        if rest >= scale {
            below_thousand(rest / scale, &mut words);
            words.push(name.to_owned());
            rest %= scale;
        }
    }
    if rest > 0 || words.is_empty() {
        below_thousand(rest, &mut words);
    }
    words
}

fn ordinal(n: u128) -> Vec<String> {
    let mut words = cardinal(n);
    if let Some(last) = words.last_mut() {
        *last = match ORDS.iter().find(|(word, _)| word == last) {
            Some((_, ord)) => (*ord).to_owned(),
            None => match last.strip_suffix('y') {
                Some(stem) => format!("{stem}ieth"),
                None => format!("{last}th"),
            },
        };
    }
    words
}

/// num2words `to_year`: `1999` is `nineteen ninety-nine`, `1905` `nineteen oh-five`, `2005`
/// `two thousand and five`.
fn year(n: u128) -> Vec<String> {
    let (high, low) = (n / 100, n % 100);
    if high == 0 || (high % 10 == 0 && low < 10) || high >= 100 {
        return cardinal(n);
    }
    let mut words = cardinal(high);
    match low {
        0 => words.push("hundred".to_owned()),
        1..=9 => {
            words.push("oh".to_owned());
            words.extend(cardinal(low));
        }
        _ => words.extend(cardinal(low)),
    }
    words
}

/// num2words of `float(text)`: the whole part, `point`, and each digit of Python's shortest form
/// of the fraction (`2.50` is `two point five`, `2.0` `two point zero`).
fn float(text: &str) -> Vec<String> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let mut words = cardinal(whole.parse().unwrap_or(0));
    let fraction = fraction.trim_end_matches('0');
    // num2words reads a float with no fraction as a whole number: `2.0` is `two`.
    if fraction.is_empty() {
        return words;
    }
    words.push("point".to_owned());
    for digit in fraction.chars() {
        words.extend(cardinal(u128::from(digit.to_digit(10).unwrap_or(0))));
    }
    words
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

/// misaki `is_number`: digits with commas and points, a leading minus at the head of a word,
/// and at most one ending such as `s`, `th`, or `'s`.
pub(crate) fn is_number(word: &str, is_head: bool) -> bool {
    if !word.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let mut word = word;
    for suffix in ["ing", "'d", "ed", "'s", "st", "nd", "rd", "th", "s"] {
        if let Some(stem) = word.strip_suffix(suffix) {
            word = stem;
            break;
        }
    }
    word.chars()
        .enumerate()
        .all(|(i, c)| c.is_ascii_digit() || c == ',' || c == '.' || (is_head && i == 0 && c == '-'))
}

/// misaki `get_number`.
pub(crate) fn get_number(
    lexicon: &Lexicon,
    word: &str,
    currency: Option<char>,
    is_head: bool,
) -> Option<String> {
    let cut = word.len()
        - word
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_lowercase() || *c == '\'')
            .map(char::len_utf8)
            .sum::<usize>();
    let (mut word, suffix) = (&word[..cut], &word[cut..]);
    let mut result: Vec<String> = Vec::new();
    if let Some(rest) = word.strip_prefix('-') {
        result.push(lexicon.lookup("minus", "", None, None).unwrap_or_default());
        word = rest;
    }
    let extend = |words: Vec<String>, result: &mut Vec<String>| {
        for w in words.iter().filter(|w| *w != "and") {
            let stress = (w == "point").then_some(-2.0);
            result.push(lexicon.lookup(w, "", stress, None).unwrap_or_default());
        }
    };
    let parse = |digits: &str| digits.parse::<u128>().ok();
    let each_digit = |digits: &str| -> Vec<String> {
        digits
            .chars()
            .filter_map(|c| c.to_digit(10))
            .flat_map(|d| cardinal(u128::from(d)))
            .collect()
    };
    let is_currency = CURRENCIES.iter().any(|(c, ..)| Some(*c) == currency);
    if is_digits(word) && ORDINALS.contains(&suffix) {
        extend(ordinal(parse(word)?), &mut result);
    } else if result.is_empty() && word.len() == 4 && !is_currency && is_digits(word) {
        extend(year(parse(word)?), &mut result);
    } else if !is_head && !word.contains('.') {
        let num = word.replace(',', "");
        if num.is_empty() {
            return None;
        }
        if num.starts_with('0') || num.len() > 3 {
            extend(each_digit(&num), &mut result);
        } else if num.len() == 3 && !num.ends_with("00") {
            extend(cardinal(parse(&num[..1])?), &mut result);
            if &num[1..2] == "0" {
                result.push(
                    lexicon
                        .lookup("O", "", Some(-2.0), None)
                        .unwrap_or_default(),
                );
                extend(cardinal(parse(&num[2..])?), &mut result);
            } else {
                extend(cardinal(parse(&num[1..])?), &mut result);
            }
        } else {
            extend(cardinal(parse(&num)?), &mut result);
        }
    } else if word.matches('.').count() > 1 || !is_head {
        for num in word.replace(',', "").split('.').filter(|n| !n.is_empty()) {
            let nonzero_tail = num.chars().skip(1).any(|c| c != '0');
            if num.starts_with('0') || (num.len() != 2 && nonzero_tail) {
                extend(each_digit(num), &mut result);
            } else {
                extend(cardinal(parse(num)?), &mut result);
            }
        }
    } else if let Some((_, unit, small)) = CURRENCIES.iter().find(|(c, ..)| Some(*c) == currency)
        && (!word.contains('.') || word.split('.').nth(1).is_some_and(|cents| cents.len() < 3))
    {
        let plain = word.replace(',', "");
        let mut pairs: Vec<(u128, &str)> = plain
            .split('.')
            .zip([*unit, *small])
            .map(|(num, unit)| (num.parse().unwrap_or(0), unit))
            .collect();
        if pairs.len() > 1 {
            if pairs[1].0 == 0 {
                pairs.truncate(1);
            } else if pairs[0].0 == 0 {
                pairs.remove(0);
            }
        }
        for (i, (num, unit)) in pairs.into_iter().enumerate() {
            if i > 0 {
                result.push(lexicon.lookup("and", "", None, None).unwrap_or_default());
            }
            extend(cardinal(num), &mut result);
            let name = if num != 1 && unit != "pence" {
                lexicon.stem_s(&format!("{unit}s"), "", None, None)
            } else {
                lexicon.lookup(unit, "", None, None)
            };
            result.push(name.unwrap_or_default());
        }
    } else {
        let plain = word.replace(',', "");
        let words = if is_digits(word) {
            cardinal(parse(word)?)
        } else if !word.contains('.') {
            if ORDINALS.contains(&suffix) {
                ordinal(parse(&plain)?)
            } else {
                cardinal(parse(&plain)?)
            }
        } else if let Some(fraction) = plain.strip_prefix('.') {
            std::iter::once("point".to_owned())
                .chain(each_digit(fraction))
                .collect()
        } else {
            float(&plain)
        };
        extend(words, &mut result);
    }
    if result.is_empty() {
        return None;
    }
    let ps = Some(result.join(" "));
    match suffix {
        "s" | "'s" => lexicon.s_ending(ps),
        "ed" | "'d" => lexicon.ed_ending(ps),
        "ing" => lexicon.ing_ending(ps),
        _ => ps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(w: Vec<String>) -> String {
        w.join(" ")
    }

    #[test]
    fn num2words_forms() {
        assert_eq!(words(cardinal(0)), "zero");
        assert_eq!(words(cardinal(101)), "one hundred one");
        assert_eq!(
            words(cardinal(1_048_576)),
            "one million forty eight thousand five hundred seventy six"
        );
        assert!(words(cardinal(999 * SCALES[0].0)).ends_with("ninety nine quintillion"));
        assert_eq!(
            words(cardinal(2_345_678_901_234_567_890_123)),
            "two three four five six seven eight nine zero one two three four five six seven \
             eight nine zero one two three"
        );
        assert_eq!(cardinal(u128::MAX).len(), 39);
        assert_eq!(words(ordinal(21)), "twenty first");
        assert_eq!(words(ordinal(100)), "one hundred th".replace(" th", "th"));
        assert_eq!(words(ordinal(20)), "twentieth");
        assert_eq!(words(year(1999)), "nineteen ninety nine");
        assert_eq!(words(year(1905)), "nineteen oh five");
        assert_eq!(words(year(2005)), "two thousand five");
        assert_eq!(words(year(2010)), "twenty ten");
        assert_eq!(words(year(1900)), "nineteen hundred");
        assert_eq!(
            words(float("3.14159")),
            "three point one four one five nine"
        );
        assert_eq!(words(float("2.0")), "two");
        assert_eq!(words(float("2.50")), "two point five");
        assert!(is_number("-5", true) && !is_number("-5", false) && is_number("1990s", true));
    }
}
