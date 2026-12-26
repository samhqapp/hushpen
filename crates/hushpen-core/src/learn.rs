//! Learn corrected words: after a paste, Hushpen reads the field a few times. When the user
//! fixes a word of the pasted text, it offers the fix as a Dictionary entry. The field text
//! stays in memory only.

use crate::dictionary::{contains_phrase, correction, words};

/// How often the field is read while it keeps focus.
pub const READ_EVERY_MS: u64 = 2_000;
/// How long a watch lasts at most.
pub const WATCH_MS: u64 = 120_000;
/// Longer field text is not read for a fix.
pub const MAX_FIELD_CHARS: usize = 65_536;

/// A word the user changed in the pasted text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    /// What the user wrote.
    pub write: String,
    /// What Hushpen pasted there.
    pub heard: String,
}

/// The watch of one paste. It keeps the field text as it was after the paste and the last fix
/// it saw, so a fix then more typing still counts.
#[derive(Debug, Clone)]
pub struct Watch {
    pasted: String,
    first: Option<String>,
    fix: Option<Fix>,
}

impl Watch {
    pub fn new(pasted: &str) -> Self {
        Self {
            pasted: pasted.trim().to_owned(),
            first: None,
            fix: None,
        }
    }

    /// Takes one read of the field: `None` when it could not be read, such as in an app that
    /// does not expose its text. Returns whether to keep watching.
    pub fn see(&mut self, value: Option<&str>) -> bool {
        let Some(value) = value else {
            return false;
        };
        if self.pasted.is_empty()
            || value.chars().nth(MAX_FIELD_CHARS).is_some()
            || value.trim().is_empty()
        {
            return false;
        }
        let Some(first) = &self.first else {
            // The paste may land after the first read; wait until the field has it.
            if value.contains(&self.pasted) {
                self.first = Some(value.to_owned());
            }
            return true;
        };
        if words(first) == words(value) {
            self.fix = None;
        } else if let Some((before, after)) = first.split_once(&self.pasted)
            // The same word can occur elsewhere in the field. Only learn an
            // edit inside the paste, and skip ambiguous duplicate pastes.
            && first.rfind(&self.pasted) == Some(before.len())
            && value.strip_prefix(before).and_then(|rest| rest.strip_suffix(after)).is_some()
            && let Some((write, heard)) = correction(first, value)
            && contains_phrase(&self.pasted, &heard)
        {
            self.fix = Some(Fix { write, heard });
        }
        true
    }

    pub fn fix(self) -> Option<Fix> {
        self.fix
    }
}

/// What the engine heard where the pasted text has `heard`. The pasted text went through the
/// rules and maybe AI cleanup, so the raw text can spell it differently: the words between the
/// same neighbors in `raw` are taken, else `heard` itself.
pub fn heard_in_raw(raw: &str, pasted: &str, heard: &str) -> String {
    if contains_phrase(raw, heard) {
        return heard.to_owned();
    }
    let fold = |list: Vec<&str>| -> Vec<String> { list.iter().map(|w| w.to_lowercase()).collect() };
    let (raw_words, shown, span) = (words(raw), fold(words(pasted)), fold(words(heard)));
    let raw_folded = fold(raw_words.clone());
    let found = (0..shown.len()).find(|&at| shown[at..].starts_with(&span));
    let Some(at) = found.filter(|&at| at > 0 && at + span.len() < shown.len()) else {
        return heard.to_owned();
    };
    let (before, after) = (&shown[at - 1], &shown[at + span.len()]);
    let mapped = raw_folded.iter().enumerate().find_map(|(left, word)| {
        if word != before {
            return None;
        }
        let right = raw_folded[left + 1..]
            .iter()
            .take(5)
            .position(|word| word == after)?;
        (1..=4)
            .contains(&right)
            .then(|| raw_words[left + 1..left + 1 + right].join(" "))
    });
    mapped.unwrap_or_else(|| heard.to_owned())
}

/// Whether an entry for `heard` needs the sentence: every word of it is a real word, as `known`
/// says, such as "cloud" for "Claude". A made-up word gets a plain fix rule instead.
pub fn needs_context(heard: &str, known: impl Fn(&str) -> bool) -> bool {
    heard.split_whitespace().all(known)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watched(pasted: &str, reads: &[Option<&str>]) -> (bool, Option<Fix>) {
        let mut watch = Watch::new(pasted);
        let going = reads.iter().all(|read| watch.see(*read));
        (going, watch.fix())
    }

    fn fix(write: &str, heard: &str) -> Option<Fix> {
        Some(Fix {
            write: write.into(),
            heard: heard.into(),
        })
    }

    #[test]
    fn a_fixed_word_in_the_pasted_text_is_found() {
        let pasted = "Send it to Zorvonto today.";
        let edited = "Hi. Send it to Zorvanta today.";
        assert_eq!(
            watched(
                pasted,
                &[Some("Hi. Send it to Zorvonto today."), Some(edited)]
            ),
            (true, fix("Zorvanta", "Zorvonto"))
        );
    }

    #[test]
    fn a_fix_then_more_typing_still_counts_and_an_undo_drops_it() {
        let pasted = "Send it to Zorvonto today.";
        let reads = [
            Some(pasted),
            Some("Send it to Zorvanta today."),
            Some("Send it to Zorvanta today. Thanks a lot and see you"),
        ];
        assert_eq!(watched(pasted, &reads).1, fix("Zorvanta", "Zorvonto"));
        let undone = [
            Some(pasted),
            Some("Send it to Zorvanta today."),
            Some(pasted),
        ];
        assert_eq!(watched(pasted, &undone).1, None);
    }

    #[test]
    fn edits_outside_the_paste_and_reads_before_it_lands_are_ignored() {
        let pasted = "see you Friday";
        let reads = [
            Some("Dear Sam,"),
            Some("Dear Sam, see you Friday"),
            Some("Dear Tom, see you Friday"),
        ];
        assert_eq!(watched(pasted, &reads), (true, None));
    }

    #[test]
    fn editing_an_earlier_copy_of_a_pasted_word_is_ignored() {
        let pasted = "see Sam Friday";
        let original = Some("Hi Sam, see Sam Friday");
        assert_eq!(
            watched(pasted, &[original, Some("Hi Tom, see Sam Friday")]).1,
            None
        );
        assert_eq!(
            watched(pasted, &[original, Some("Hi Sam, see Tom Friday")]).1,
            fix("Tom", "Sam")
        );
        let duplicate = [
            Some("see Sam Friday. see Sam Friday"),
            Some("see Tom Friday. see Sam Friday"),
        ];
        assert_eq!(watched(pasted, &duplicate).1, None);
    }

    #[test]
    fn the_field_limit_counts_characters() {
        let prefix = "界".repeat(MAX_FIELD_CHARS / 2);
        let original = format!("{prefix} see Sam Friday");
        let edited = format!("{prefix} see Tom Friday");
        assert_eq!(
            watched("see Sam Friday", &[Some(&original), Some(&edited)]),
            (true, fix("Tom", "Sam"))
        );
        assert!(!Watch::new("").see(Some(&original)));
    }

    #[test]
    fn an_unreadable_or_emptied_field_ends_the_watch_quietly() {
        let pasted = "Send it to Zorvonto today.";
        let fixed = "Send it to Zorvanta today.";
        // An Electron field that does not expose AXValue: the watch ends with what it had.
        assert_eq!(watched(pasted, &[None]), (false, None));
        assert_eq!(
            watched(pasted, &[Some(pasted), Some(fixed), None]),
            (false, fix("Zorvanta", "Zorvonto"))
        );
        // A chat app clears the field on send.
        assert_eq!(
            watched(pasted, &[Some(pasted), Some(fixed), Some("")]),
            (false, fix("Zorvanta", "Zorvonto"))
        );
        let huge = "a ".repeat(MAX_FIELD_CHARS);
        assert!(!Watch::new(pasted).see(Some(&huge)));
    }

    #[test]
    fn heard_maps_back_to_the_raw_text() {
        assert_eq!(
            heard_in_raw("ask cloud about it", "Ask cloud about it.", "cloud"),
            "cloud"
        );
        // Cleanup changed "zorvonto" to "Zorvont"; the neighbors find the raw words.
        assert_eq!(
            heard_in_raw(
                "send it to zor von to today",
                "Send it to Zorvont today.",
                "Zorvont"
            ),
            "zor von to"
        );
        // No neighbors to anchor on: keep what was pasted.
        assert_eq!(
            heard_in_raw("something else", "Zorvont", "Zorvont"),
            "Zorvont"
        );
    }

    #[test]
    fn real_words_need_the_sentence_and_made_up_words_do_not() {
        let known = |word: &str| ["cloud", "pie", "torch"].contains(&word);
        assert!(needs_context("cloud", known));
        assert!(needs_context("pie torch", known));
        assert!(!needs_context("Zorvonto", known));
        assert!(!needs_context("pie zorch", known));
    }
}
