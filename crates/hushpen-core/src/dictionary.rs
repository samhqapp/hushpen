//! The personal dictionary: words that go into the whisper prompt, and "heard as" to "write as"
//! replacements that run on the cleaned text. Pure logic; the entries live in the store.
//!
//! An entry's `phrase` is what to write. Without `heard_as` it is a word for the prompt only.
//! With `heard_as`, the phrase also replaces that spoken text after the cleanup rules ran.

use std::collections::{HashMap, HashSet};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// The prompt never goes over this many estimated tokens.
pub const PROMPT_TOKEN_CAP: usize = 150;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    /// What to write. Never empty.
    pub phrase: String,
    /// What the engine hears. `None` makes the entry a prompt word only.
    pub heard_as: Option<String>,
    /// "Heard as" is a real word, such as "cloud" for "Claude". Such an entry never replaces
    /// text by itself: only AI cleanup changes the word, when the sentence means it.
    pub needs_context: bool,
}

/// A named snippet is stored with the other replacements, but it is a complete
/// dictation command. Its contents are never spelling hints.
impl Entry {
    pub fn is_snippet(&self) -> bool {
        !self.needs_context && self.heard_as.as_deref().is_some_and(is_snippet_command)
    }
}

pub fn is_snippet_command(text: &str) -> bool {
    let mut words = text.split_whitespace();
    words
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("snippet"))
        && words.next().is_some()
}

fn heard_key(text: &str) -> String {
    if is_snippet_command(text) {
        folded(text.trim_end_matches(['.', '!', '?', '。', '！', '？']))
    } else {
        folded(text)
    }
}

/// Ignore punctuation added at the end by the recognizer, but never expand
/// a mention inside a sentence. Return the saved text without running cleanup.
pub fn snippet(text: &str, entries: &[Entry]) -> Option<String> {
    if !is_snippet_command(text) {
        return None;
    }
    let command = heard_key(&normalize(text));
    entries.iter().find_map(|entry| {
        (entry.is_snippet() && heard_key(entry.heard_as.as_deref()?) == command)
            .then(|| entry.phrase.clone())
    })
}

/// The words of `text` without the punctuation around them.
pub(crate) fn words(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .map(|w| {
            let wrapper = |c: char| "\"“”'‘’()[]{},!?:;…。！？，".contains(c);
            w.trim_start_matches(wrapper)
                .trim_end_matches(|c| c == '.' || wrapper(c))
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Suggest a short replacement only when the surrounding words anchor both copies.
/// The caller must show both phrases for review before saving.
pub fn correction(original: &str, edited: &str) -> Option<(String, String)> {
    if [original, edited]
        .iter()
        .any(|s| s.chars().nth(crate::learn::MAX_FIELD_CHARS).is_some())
    {
        return None;
    }
    let (a, b) = (words(original), words(edited));
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let heard = &a[start..a.len() - end];
    let write = &b[start..b.len() - end];
    if start + end < 2
        || ![heard, write].iter().all(|span| {
            (1..=4).contains(&span.len())
                && span.iter().all(|word| {
                    word.len() <= 80
                        && word.chars().any(char::is_alphabetic)
                        && !word.contains(['@', '/', '=', ':'])
                })
        })
    {
        return None;
    }
    Some((write.join(" "), heard.join(" ")))
}

/// Rough token count: one token for each 4 characters, rounded up.
pub fn estimated_tokens(chars: usize) -> usize {
    chars.div_ceil(4)
}

/// Why a phrase was not saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    EmptyPhrase,
    /// Another entry already writes this phrase.
    DuplicatePhrase(String),
    /// Another entry already replaces this spoken text.
    DuplicateHeardAs(String),
}

impl Refusal {
    pub fn message(&self) -> String {
        match self {
            Self::EmptyPhrase => "Enter the word or phrase to write.".to_owned(),
            Self::DuplicatePhrase(phrase) => {
                format!("\u{201c}{phrase}\u{201d} is already in the dictionary.")
            }
            Self::DuplicateHeardAs(heard) => {
                format!("\u{201c}{heard}\u{201d} already has a replacement.")
            }
        }
    }
}

/// Trims the text and joins its words with single spaces.
pub fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fold(text: &str) -> impl Iterator<Item = char> + '_ {
    text.nfd()
        .flat_map(char::to_lowercase)
        .map(|ch| if ch == 'ς' { 'σ' } else { ch })
}

fn folded(text: &str) -> String {
    fold(text).collect()
}

/// How long a query is for the trigram index, which drops accent marks on letters of any script:
/// the characters that are not marks.
pub fn search_len(query: &str) -> usize {
    search_fold(query)
        .chars()
        .filter(|&c| !is_combining_mark(c))
        .count()
}

/// Lower case without the accents of Latin letters, for a text search. It matches what the
/// trigram index of the history does from three characters on, so a shorter search can do the
/// same. Marks of other scripts stay: they change which letter it is. The result is composed, so
/// that a letter and its mark find the single character, and the other way round.
pub fn search_fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(text.len());
    let mut latin = false;
    for ch in text.chars() {
        if is_combining_mark(ch) {
            if !latin {
                out.push(ch);
            }
            continue;
        }
        let base = std::iter::once(ch).nfd().next().unwrap_or(ch);
        latin = base.is_ascii_alphabetic();
        let kept = if latin { base } else { ch };
        out.extend(kept.to_lowercase().map(|c| if c == 'ς' { 'σ' } else { c }));
    }
    out.nfc().collect()
}

// Normalize each base with all its marks so accent order is canonical.
// The original byte offset keeps replacements out of the middle of a letter.
fn match_chars(text: &str) -> Vec<(usize, char)> {
    if text.is_ascii() {
        return text
            .char_indices()
            .map(|(i, c)| (i, c.to_ascii_lowercase()))
            .collect();
    }
    let mut chars = Vec::new();
    let mut start = 0;
    for end in text
        .char_indices()
        .skip(1)
        .filter_map(|(i, c)| (!is_combining_mark(c)).then_some(i))
        .chain([text.len()])
    {
        chars.extend(fold(&text[start..end]).map(|c| (start, c)));
        start = end;
    }
    chars
}

/// Checks a new or edited entry against the others and returns what to store. `editing` is the
/// id of the entry being changed, which does not clash with itself. A blank `heard_as` means
/// none.
pub fn validate(
    phrase: &str,
    heard_as: Option<&str>,
    existing: &[Entry],
    editing: Option<i64>,
) -> Result<(String, Option<String>), Refusal> {
    let heard_as = heard_as.map(normalize).filter(|heard| !heard.is_empty());
    let phrase = if heard_as.as_deref().is_some_and(is_snippet_command) {
        phrase.trim().to_owned()
    } else {
        normalize(phrase)
    };
    if phrase.is_empty() {
        return Err(Refusal::EmptyPhrase);
    }
    let others = || existing.iter().filter(|entry| Some(entry.id) != editing);
    let key = folded(&phrase);
    if others().any(|entry| folded(&entry.phrase) == key) {
        return Err(Refusal::DuplicatePhrase(phrase));
    }
    if let Some(heard) = &heard_as {
        let key = heard_key(heard);
        if others().any(|entry| entry.heard_as.as_deref().map(heard_key).as_deref() == Some(&key)) {
            return Err(Refusal::DuplicateHeardAs(heard.clone()));
        }
    }
    Ok((phrase, heard_as))
}

/// The whisper initial prompt: the phrases joined by ", ", oldest entry first (ascending id),
/// repeats left out. A phrase that would take the prompt over [`PROMPT_TOKEN_CAP`] estimated
/// tokens is left out whole, and later phrases that still fit are kept. The same entries always
/// give the same prompt. Empty when there is nothing to say.
pub fn build_prompt(entries: &[Entry]) -> String {
    let mut ordered: Vec<&Entry> = entries.iter().filter(|entry| !entry.is_snippet()).collect();
    ordered.sort_by_key(|entry| entry.id);
    let mut prompt = String::new();
    let mut chars = 0;
    let mut seen = HashSet::new();
    for entry in ordered {
        let phrase = normalize(&entry.phrase);
        if phrase.is_empty() || !seen.insert(folded(&phrase)) {
            continue;
        }
        let added = phrase.chars().count() + if prompt.is_empty() { 0 } else { 2 };
        if estimated_tokens(chars + added) > PROMPT_TOKEN_CAP {
            continue;
        }
        if !prompt.is_empty() {
            prompt.push_str(", ");
        }
        prompt.push_str(&phrase);
        chars += added;
    }
    prompt
}

/// The initial prompt to give the speech model `model_id`, or `None` when there is nothing to
/// say or the model takes no prompt. Parakeet has no prompt input, so only Whisper is biased
/// by the dictionary; the replacements still run on the text of every model.
pub fn prompt_for_model(model_id: &str, entries: &[Entry]) -> Option<String> {
    if matches!(
        model_id,
        crate::catalog::SPEECH_DEFAULT | crate::catalog::SPEECH_UNIFIED
    ) {
        return None;
    }
    Some(build_prompt(entries)).filter(|prompt| !prompt.is_empty())
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || is_combining_mark(c)
}

struct Pattern {
    /// Folded, with each run of spaces as one `' '`.
    heard: Vec<char>,
    write: String,
}

impl Pattern {
    /// The index after the match at `at`, when the pattern matches there as whole words.
    fn matches(&self, text: &[(usize, char)], at: usize) -> Option<usize> {
        let first = *self.heard.first()?;
        if at > 0 && (text[at].0 == text[at - 1].0 || (is_word(first) && is_word(text[at - 1].1))) {
            return None;
        }
        let mut end = at;
        for &wanted in &self.heard {
            if wanted == ' ' {
                let start = end;
                while end < text.len() && text[end].1.is_whitespace() {
                    end += 1;
                }
                if end == start {
                    return None;
                }
            } else {
                if text.get(end)?.1 != wanted {
                    return None;
                }
                end += 1;
            }
        }
        let last = *self.heard.last()?;
        if let Some(&(offset, next)) = text.get(end)
            && (offset == text[end - 1].0
                || is_combining_mark(next)
                || (is_word(last) && is_word(next)))
        {
            return None;
        }
        Some(end)
    }
}

/// Whether `text` has `phrase` as whole words, ignoring case and the amount of space.
pub fn contains_phrase(text: &str, phrase: &str) -> bool {
    contains(&match_chars(text), phrase)
}

fn contains(chars: &[(usize, char)], phrase: &str) -> bool {
    let pattern = Pattern {
        heard: fold(&normalize(phrase)).collect(),
        write: String::new(),
    };
    if pattern.heard.is_empty() {
        return false;
    }
    (0..chars.len())
        .any(|at| chars[at].1 == pattern.heard[0] && pattern.matches(chars, at).is_some())
}

/// The phrases of `entries` that `text` has, in entry order and with repeats left out. A cleanup
/// model may be told to keep these words, and its answer is checked for them.
/// After them come the [`hint`]s of the real-word entries whose "heard as" the text has.
pub fn phrases_in(text: &str, entries: &[Entry]) -> Vec<String> {
    if entries.is_empty() {
        return Vec::new();
    }
    let chars = match_chars(text);
    let mut seen = HashSet::new();
    let words = entries
        .iter()
        .filter(|entry| !entry.is_snippet())
        .map(|entry| normalize(&entry.phrase))
        .filter(|phrase| contains(&chars, phrase) && seen.insert(folded(phrase)));
    let hints = entries.iter().filter_map(|entry| {
        let heard = normalize(entry.heard_as.as_deref()?);
        (entry.needs_context && contains(&chars, &heard))
            .then(|| hint(&heard, &normalize(&entry.phrase)))
    });
    words.collect::<Vec<_>>().into_iter().chain(hints).collect()
}

const HINT: char = '\u{1f}';

/// A keep item that is not a word to keep but a hint for AI cleanup: `heard` may be a
/// mishearing of `write`.
pub fn hint(heard: &str, write: &str) -> String {
    format!("{HINT}{heard}{HINT}{write}")
}

/// The heard and written halves of a [`hint`], or `None` for a word to keep.
pub fn split_hint(item: &str) -> Option<(&str, &str)> {
    item.strip_prefix(HINT)?.split_once(HINT)
}

/// The keep items that apply to `text`, a piece of a longer text: its words and the hints whose
/// "heard as" it has.
pub fn keep_in(text: &str, keep: &[String]) -> Vec<String> {
    if keep.is_empty() {
        return Vec::new();
    }
    let chars = match_chars(text);
    keep.iter()
        .filter(|item| contains(&chars, split_hint(item).map_or(item.as_str(), |(h, _)| h)))
        .cloned()
        .collect()
}

/// Replaces each "heard as" text in `text` with its phrase. Matching is on whole words and
/// ignores case; the phrase is written as stored. One pass over the input, so a written phrase
/// is never replaced again. Where two entries match at the same place the longer one wins.
pub fn apply(text: &str, entries: &[Entry]) -> String {
    let mut patterns: Vec<Pattern> = entries
        .iter()
        .filter(|entry| !entry.needs_context && !entry.is_snippet())
        .filter_map(|entry| {
            let heard = entry.heard_as.as_deref().map(normalize)?;
            (!heard.is_empty()).then(|| Pattern {
                heard: fold(&heard).collect(),
                write: entry.phrase.clone(),
            })
        })
        .collect();
    if patterns.is_empty() {
        return text.to_owned();
    }
    patterns.sort_by_key(|pattern| std::cmp::Reverse(pattern.heard.len()));
    let mut by_first: HashMap<char, Vec<usize>> = HashMap::new();
    for (index, pattern) in patterns.iter().enumerate() {
        by_first.entry(pattern.heard[0]).or_default().push(index);
    }

    let chars = match_chars(text);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut copied = 0;
    while at < chars.len() {
        let found = by_first.get(&chars[at].1).and_then(|candidates| {
            candidates
                .iter()
                .find_map(|&index| patterns[index].matches(&chars, at).map(|end| (index, end)))
        });
        match found {
            Some((index, end)) => {
                out.push_str(&text[copied..chars[at].0]);
                out.push_str(&patterns[index].write);
                copied = chars.get(end).map_or(text.len(), |&(offset, _)| offset);
                at = end;
            }
            None => {
                at += 1;
            }
        }
    }
    out.push_str(&text[copied..]);
    out
}

#[cfg(test)]
mod tests;
