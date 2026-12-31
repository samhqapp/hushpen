//! Finds a name that a cleanup model wrote and the speaker did not say ("mic" as "Mike").

use super::{align, word_key};
use crate::dictionary;

/// True where a capital letter says nothing: the word opens the text, a line, a sentence or a
/// quote.
fn opens(before: Option<&str>, word: &str) -> bool {
    before.is_none_or(|word| word.ends_with(['.', '?', '!', ':', '…', '-', '*', '•', '"', '”']))
        || word.starts_with(['"', '“', '('])
}

/// A capital and then lower case, as names are written. "PR" and "III" are not names.
fn looks_like_a_name(word: &str) -> bool {
    let mut letters = word.chars().filter(|c| c.is_alphabetic());
    letters.next().is_some_and(char::is_uppercase)
        && letters.next().is_some_and(char::is_lowercase)
        && !word.contains(['\'', '’'])
}

/// The first name in `output` that is not in `input`. A new spelling of a name that was there
/// ("Jon" as "John"), words joined into one ("git hub" as "GitHub") and the dictionary words in
/// `keep` are not new names.
pub(super) fn invented<'a>(input: &str, output: &'a str, keep: &[String]) -> Option<&'a str> {
    let said: Vec<&str> = input.split_whitespace().collect();
    let keys: Vec<String> = said.iter().map(|word| word_key(word, false)).collect();
    let mut joined = keys.concat();
    for item in keep {
        let write = dictionary::split_hint(item).map_or(item.as_str(), |(_, write)| write);
        joined.push(' ');
        joined.push_str(&word_key(write, false));
    }
    output.lines().find_map(|line| {
        let written: Vec<&str> = line.split_whitespace().collect();
        let line_keys: Vec<String> = written.iter().map(|word| word_key(word, false)).collect();
        let mut pairs = None;
        (0..written.len()).find_map(|at| {
            let word = written[at];
            let before = at.checked_sub(1).map(|i| written[i]);
            if !looks_like_a_name(word) || opens(before, word) || joined.contains(&line_keys[at]) {
                return None;
            }
            // The words of the input that this one stands in for.
            let pairs = pairs
                .get_or_insert_with(|| align(&keys, &line_keys))
                .as_ref()?;
            let from = pairs[..at]
                .iter()
                .rev()
                .flatten()
                .next()
                .map_or(0, |i| i + 1);
            let to = pairs[at..].iter().flatten().next().copied();
            let respelled = said[from..to.unwrap_or(said.len()).max(from)]
                .iter()
                .any(|word| looks_like_a_name(word));
            (!respelled).then_some(word)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_nobody_said_is_found() {
        for (input, output, name) in [
            (
                "Hello, mic testing one two.",
                "Hello, Mike testing one two.",
                "Mike",
            ),
            (
                "Send it to the client.",
                "Send it to Sarah the client.",
                "Sarah",
            ),
        ] {
            assert_eq!(invented(input, output, &[]), Some(name));
        }
    }

    #[test]
    fn fixes_of_the_words_that_were_said_pass() {
        for (input, output) in [
            ("ask mike to test the mic", "Ask Mike to test the mic."),
            ("Push it to git hub today.", "Push it to GitHub today."),
            ("I met Jon and Priya.", "I met John and Priya."),
            ("um it works. so ship it", "It works. Ship it."),
            ("the third world war three", "The third World War III."),
            ("first apples then pears", "- Apples\n- Pears"),
            ("i think it's fine", "I think It's fine."),
        ] {
            assert_eq!(invented(input, output, &[]), None, "{output}");
        }
        let keep = [dictionary::hint("cloud", "Claude")];
        assert_eq!(invented("ask cloud now", "Ask Claude now.", &keep), None);
    }
}
