//! "Mic testing, one two three": speech models write the name "Mike" there, or "like" and "my".

use super::token::Tok;

/// The words of a microphone test besides numbers. A dictation with any other word is not one.
const TEST_WORDS: [&str; 21] = [
    "hello", "hi", "hey", "okay", "ok", "so", "this", "is", "a", "just", "now", "again", "the",
    "and", "mic", "mike", "mikes", "like", "my", "make", "check",
];
const TESTING: [&str; 5] = ["test", "testing", "tests", "check", "checking"];
const NAME: [&str; 3] = ["mike", "mikes", "mike's"];
/// Heard for "mic" as well, but common words: they need a counted number after the test.
const SOUNDS_LIKE: [&str; 3] = ["like", "my", "make"];
const DIGITS: [&str; 11] = [
    "zero", "oh", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
];

fn is_number(key: &str) -> bool {
    DIGITS.contains(&key) || (!key.is_empty() && key.chars().all(|c| c.is_ascii_digit()))
}

fn is(key: Option<&String>, list: &[&str]) -> bool {
    key.is_some_and(|key| list.contains(&key.as_str()))
}

/// Writes "mic" for a name or a word the model heard in its place, only when the whole dictation
/// is a microphone test. "I saw Mike testing the build", "Hello Mike, just testing" and "this is
/// Mike testing" keep the name.
pub(super) fn restore_mic(mut tokens: Vec<Tok>) -> Vec<Tok> {
    let keys: Vec<Option<String>> = tokens.iter().map(Tok::key).collect();
    let known = |key: &String| {
        TEST_WORDS.contains(&key.as_str())
            || TESTING.contains(&key.as_str())
            || NAME.contains(&key.as_str())
            || is_number(key)
    };
    if !keys.iter().flatten().all(known) {
        return tokens;
    }
    let counted = keys.iter().flatten().any(|key| is_number(key));
    let mut at = 0;
    while at < tokens.len() {
        let key = keys[at].as_ref();
        let before = at.checked_sub(1).and_then(|i| keys[i].as_ref());
        let introduced = is(before, &["is"]);
        let tested = is(keys.get(at + 1).and_then(Option::as_ref), &TESTING);
        let after_test = is(before, &TESTING);
        if (is(key, &NAME) && ((tested && !introduced) || after_test))
            || (is(key, &SOUNDS_LIKE) && tested && counted)
        {
            let capital = tokens[at]
                .word()
                .is_some_and(|w| w.starts_with(char::is_uppercase));
            let mic = if capital && at == 0 { "Mic" } else { "mic" };
            // "testing Mike Mike": the name said again right after is the same word.
            tokens[at] = Tok::Word(mic.to_owned());
            at += 1;
            while is(keys.get(at).and_then(Option::as_ref), &NAME) {
                tokens[at] = Tok::Word("mic".to_owned());
                at += 1;
            }
            continue;
        }
        at += 1;
    }
    tokens
}
