//! Long and selected text on its way through a cleanup model. A model reads and writes about 2000
//! tokens at once, so a long text goes to it in pieces, as on a computer.

use crate::system_llm::result;
use crate::{CleanupOptions, CleanupPart, CleanupParts, CleanupResult, MobileError};
use hushpen_core::cleanup::{
    outcome::Outcome,
    pieces::{pieces, starts_correction},
};

/// The longest text one job gets, as on a computer: near 350 tokens of English.
pub(crate) const PIECE_CHARS: usize = 1500;
/// The longest part of a selected text whose parts are shown one by one. On a slow phone (S1-mini, two
/// threads) 200 characters took 11 s, 300 took 15 s and 600 took 29 s, and 900 never finished in the
/// 30 s that a piece has. This is half of that time.
pub(crate) const PART_CHARS: usize = 300;
/// So many timeouts or errors one after the other end the work: at 30 s each, a long text would
/// keep a person waiting for nothing.
const FAILURES: usize = 2;
/// A line with fewer words is a name, an item or a greeting. Alone, it only gains a period.
const LINE_WORDS: usize = 4;

/// Runs the rules over dictated `raw`, then `model` over each piece. `model` gives the text it was given
/// back with every outcome but `used`.
pub(crate) fn clean_pieces(
    raw: &str,
    options: &CleanupOptions,
    model: impl FnMut(&str) -> Result<CleanupResult, MobileError>,
) -> Result<CleanupResult, MobileError> {
    let mut run = Run::new(model, options.selected_text);
    if options.selected_text {
        return run.selected(raw);
    }
    let rule = options.rule_text(raw)?;
    if rule.is_empty() {
        return Ok(result(rule, Outcome::Off));
    }
    let (text, used) = run.text(&rule)?;
    Ok(run.done(text, used))
}

/// A dictated `rule` in pieces of at most `max` characters, for a model that takes no more in the time
/// it has. It counts like [`clean_pieces`]. With `whole`, as for selected text, one piece that fails
/// gives all of `rule` back as it was.
pub(crate) fn in_pieces(
    rule: &str,
    max: usize,
    whole: bool,
    model: impl FnMut(&str) -> Result<CleanupResult, MobileError>,
) -> Result<CleanupResult, MobileError> {
    let mut run = Run::new(model, whole);
    let (text, used) = run.each(with_corrections(rule, max))?;
    if whole && run.stopped {
        return Ok(run.done(rule.to_owned(), false));
    }
    Ok(run.done(text, used))
}

/// [`pieces`] of `rule`, where a spoken correction goes with the piece that it corrects.
fn with_corrections(rule: &str, max: usize) -> Vec<(&str, &str)> {
    let rule = rule.trim();
    let mut out: Vec<(&str, &str)> = Vec::new();
    // Where the last piece of `out` starts, and where the next one does.
    let (mut start, mut at) = (0, 0);
    for (piece, gap) in pieces(rule, max) {
        let end = at + piece.len();
        match out.last_mut() {
            // Two pieces at once still fit the time of one, and of the model.
            Some(last)
                if starts_correction(piece)
                    && rule[start..end].chars().count() <= (2 * max).min(PIECE_CHARS) =>
            {
                *last = (&rule[start..end], gap);
            }
            _ => {
                start = at;
                out.push((piece, gap));
            }
        }
        at = end + gap.len();
    }
    out
}

/// Runs `model` over a selected text part by part and tells `parts` about each one. A part that fails
/// keeps its words and the next one runs. After a cancel no part is reported any more.
pub(crate) fn clean_parts(
    raw: &str,
    mut model: impl FnMut(&str) -> Result<CleanupResult, MobileError>,
    cancelled: impl Fn() -> bool,
    parts: &dyn CleanupParts,
) -> Result<CleanupResult, MobileError> {
    check_selected(raw)?;
    let split = split(raw);
    parts.begin(u32::try_from(split.len()).unwrap_or(u32::MAX));
    let mut text = String::with_capacity(raw.len());
    let mut used = false;
    let mut failed = None;
    // The failures in a row after which the rest would only fail the same way.
    let mut left = FAILURES;
    let mut last = String::new();
    for (index, &original) in split.iter().enumerate() {
        let done = if left > 0 && !cancelled() {
            Run::new(&mut model, false).part_of_text(original)?
        } else {
            CleanupResult {
                text: original.to_owned(),
                outcome: last.clone(),
            }
        };
        if cancelled() {
            text.extend(split[index..].iter().copied());
            failed = Some(Outcome::Timeout.key().to_owned());
            break;
        }
        let is = |outcome: Outcome| done.outcome == outcome.key();
        used |= is(Outcome::Used);
        left = if is(Outcome::Unavailable) {
            0
        } else if is(Outcome::Timeout) || is(Outcome::Error) {
            left.saturating_sub(1)
        } else {
            FAILURES
        };
        if !is(Outcome::Used) && !is(Outcome::Off) {
            failed.get_or_insert_with(|| done.outcome.clone());
        }
        last.clone_from(&done.outcome);
        text.push_str(&done.text);
        parts.done(CleanupPart {
            original: original.to_owned(),
            text: done.text,
            outcome: done.outcome,
        });
    }
    Ok(CleanupResult {
        text,
        outcome: match failed {
            _ if used => Outcome::Used.key().into(),
            Some(outcome) => outcome,
            None => Outcome::Off.key().into(),
        },
    })
}

/// `raw` in parts that give it back when they are joined. A part ends at a blank line, and before a line
/// that would make it longer than [`PART_CHARS`]. Only a longer line is cut, at the end of a sentence.
/// The white space between two parts belongs to the first of them.
fn split(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut at) = (0, 0);
    let (mut words, mut closed) = (false, false);
    for line in raw.split_inclusive('\n') {
        let blank = line.trim().is_empty();
        let long = raw[start..at].chars().count() + line.trim_end().chars().count() > PART_CHARS;
        if words && !blank && (closed || long) {
            parts.push(&raw[start..at]);
            start = at;
            closed = false;
        }
        at += line.len();
        words |= !blank;
        closed |= blank && words;
        if !blank && line.trim().chars().count() > PART_CHARS {
            let mut cuts = pieces(line, PART_CHARS);
            // The rest of the line stays open for the white space behind it.
            cuts.pop();
            let mut cut = at - line.trim_start().len();
            for (piece, gap) in cuts {
                cut += piece.len() + gap.len();
                parts.push(&raw[start..cut]);
                start = cut;
            }
        }
    }
    if start < raw.len() {
        parts.push(&raw[start..]);
    }
    parts
}

fn check_selected(raw: &str) -> Result<(), MobileError> {
    if raw.trim().is_empty() {
        return Err(MobileError::invalid("there is no text"));
    }
    if raw.len() > 1024 * 1024 {
        return Err(MobileError::invalid("cleanup text exceeds 1 MiB"));
    }
    Ok(())
}

/// What starts an item of a list: a dash, a bullet or a number such as `2.` or `(3)`.
fn list_mark(line: &str) -> Option<&str> {
    let mark = line.split_whitespace().next()?;
    let number = mark
        .trim_start_matches('(')
        .strip_suffix(['.', ')', ':'])
        .is_some_and(|digits| {
            (1..=3).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
        });
    (number || !mark.contains(char::is_alphanumeric)).then_some(mark)
}

/// A model can drop the dash or the number of a list item.
fn lost_mark(line: &str, cleaned: &str) -> bool {
    list_mark(line).is_some_and(|mark| !cleaned.trim_start().starts_with(mark))
}

struct Run<M> {
    model: M,
    /// One failed piece fails the whole text.
    whole: bool,
    failed: Option<String>,
    /// After a timeout or a crash the next piece would only fail the same way.
    stopped: bool,
    /// The model gave words that could not take the place of a line.
    rejected: bool,
}

impl<M: FnMut(&str) -> Result<CleanupResult, MobileError>> Run<M> {
    fn new(model: M, whole: bool) -> Self {
        Self {
            model,
            whole,
            failed: None,
            stopped: false,
            rejected: false,
        }
    }

    /// `used` says whether `text` has words of the model. Without them and without a failure
    /// there was nothing to clean.
    fn done(self, text: String, used: bool) -> CleanupResult {
        CleanupResult {
            text,
            outcome: match self.failed {
                _ if used => Outcome::Used.key().into(),
                Some(outcome) => outcome,
                None if self.rejected => Outcome::GuardRejected.key().into(),
                None => Outcome::Off.key().into(),
            },
        }
    }

    /// `rule` after the model, and whether the model changed a piece of it. A piece that the model
    /// fails stays as it is.
    fn text(&mut self, rule: &str) -> Result<(String, bool), MobileError> {
        self.each(pieces(rule, PIECE_CHARS))
    }

    /// The same for pieces that are cut already, each with the space that followed it.
    fn each(&mut self, pieces: Vec<(&str, &str)>) -> Result<(String, bool), MobileError> {
        let mut text = String::new();
        let mut used = false;
        for (piece, gap) in pieces {
            if self.stopped {
                text.push_str(piece);
            } else {
                let done = (self.model)(piece)?;
                if done.outcome == Outcome::Used.key() {
                    used = true;
                } else {
                    self.stopped = self.whole || done.outcome != Outcome::GuardRejected.key();
                    self.failed.get_or_insert(done.outcome);
                }
                text.push_str(&done.text);
            }
            text.push_str(gap);
        }
        Ok((text, used))
    }

    /// Text that a person selected goes back over the same place, so its line breaks and the space
    /// around it stay. It is cleaned whole or not at all: a half would look finished.
    fn selected(self, raw: &str) -> Result<CleanupResult, MobileError> {
        check_selected(raw)?;
        self.part_of_text(raw)
    }

    /// The same for one part. It comes back as it was when the model stopped inside it.
    fn part_of_text(mut self, raw: &str) -> Result<CleanupResult, MobileError> {
        let lines: Vec<&str> = raw.split('\n').collect();
        let mut out: Vec<String> = Vec::with_capacity(lines.len());
        let mut used = false;
        for block in lines.chunk_by(|a, b| a.trim().is_empty() == b.trim().is_empty()) {
            used |= self.block(block, &mut out)?;
            if self.stopped {
                return Ok(self.done(raw.to_owned(), false));
            }
        }
        Ok(self.done(out.join("\n"), used))
    }

    /// Lines without a blank one between them. They are cleaned together, because a model reads a
    /// list better than its items, and one by one when the lines do not come back or the model changes
    /// too much, as S1-mini does with lines in two languages. True when words of the model are in `out`.
    fn block(&mut self, lines: &[&str], out: &mut Vec<String>) -> Result<bool, MobileError> {
        if lines[0].trim().is_empty() {
            out.extend(lines.iter().map(|&line| line.to_owned()));
            return Ok(false);
        }
        let nested = lines[1..].iter().any(|line| line.starts_with([' ', '\t']));
        if lines.len() > 1 && !nested {
            let before = self.failed.take();
            let (cleaned, used) = self.part(&lines.join("\n"))?;
            let refused = self.failed.as_deref() == Some(Outcome::GuardRejected.key())
                && (self.whole || !self.stopped);
            if refused {
                self.failed = None;
                self.stopped = false;
                self.rejected = true;
            }
            self.failed = before.or(self.failed.take());
            let cleaned: Vec<&str> = cleaned.split('\n').collect();
            let back = !refused
                && cleaned.len() == lines.len()
                && lines
                    .iter()
                    .zip(&cleaned)
                    .all(|(line, cleaned)| !cleaned.trim().is_empty() && !lost_mark(line, cleaned));
            if back || self.stopped {
                out.extend(cleaned.into_iter().map(str::to_owned));
                return Ok(used);
            }
        }
        let mut kept = false;
        for &line in lines {
            if lines.len() == 1 || line.split_whitespace().count() >= LINE_WORDS {
                let (cleaned, used) = self.part(line)?;
                if !cleaned.contains('\n') && !lost_mark(line, &cleaned) {
                    kept |= used;
                    out.push(cleaned);
                    continue;
                }
                self.rejected |= used;
            }
            out.push(line.to_owned());
        }
        Ok(kept)
    }

    /// `text` after the model, with the space around it. The rules are for speech: they would put
    /// all lines into one, and a period behind each item of a list.
    fn part(&mut self, text: &str) -> Result<(String, bool), MobileError> {
        let (cleaned, used) = self.text(text.trim())?;
        let start = text.len() - text.trim_start().len();
        let end = text.trim_end().len();
        let cleaned = format!("{}{cleaned}{}", &text[..start], &text[end..]);
        Ok((cleaned, used))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(selected_text: bool) -> CleanupOptions {
        CleanupOptions {
            rules: true,
            spoken_punctuation: false,
            profile: "general".into(),
            selected_text,
            language: String::new(),
        }
    }

    fn clean(
        raw: &str,
        selected: bool,
        mut model: impl FnMut(&str) -> (String, Outcome),
    ) -> (String, String) {
        let done = clean_pieces(raw, &options(selected), |piece| {
            let (text, outcome) = model(piece);
            Ok(result(text, outcome))
        })
        .unwrap();
        (done.text, done.outcome)
    }

    fn loud(text: &str) -> (String, Outcome) {
        (text.to_uppercase(), Outcome::Used)
    }

    #[test]
    fn a_long_dictation_goes_to_the_model_in_pieces() {
        let raw = "We meet at ten. ".repeat(300);
        let mut sizes = Vec::new();
        let (text, outcome) = clean(&raw, false, |piece| {
            sizes.push(piece.chars().count());
            loud(piece)
        });
        assert_eq!(
            (text, outcome.as_str()),
            (raw.trim().to_uppercase(), "used")
        );
        assert!(sizes.len() > 3 && sizes.iter().all(|&size| size <= PIECE_CHARS));
    }

    #[test]
    fn a_rejected_piece_keeps_its_words_and_a_timeout_ends_the_rest() {
        let raw = "We meet at ten. ".repeat(300);
        let mut calls = 0;
        let (text, outcome) = clean(&raw, false, |piece| {
            calls += 1;
            match calls {
                1 => (piece.to_owned(), Outcome::GuardRejected),
                2 => loud(piece),
                _ => (piece.to_owned(), Outcome::Timeout),
            }
        });
        assert_eq!((calls, outcome.as_str()), (3, "used"));
        assert_eq!(text.to_uppercase(), raw.trim().to_uppercase());
        assert!(text.starts_with("We meet") && text.ends_with("We meet at ten."));
        assert_eq!(clean(" um ", false, loud), (String::new(), "off".into()));
    }

    #[test]
    fn a_spoken_correction_stays_with_the_piece_it_corrects() {
        let raw = "We meet at ten in the hall. No wait, at eleven. Then we go for lunch.";
        let mut seen = Vec::new();
        let done = in_pieces(raw, 30, false, |piece| {
            seen.push(piece.to_owned());
            Ok(result(piece.to_uppercase(), Outcome::Used))
        })
        .unwrap();
        assert_eq!(done.text, raw.to_uppercase());
        assert_eq!(
            seen,
            [
                "We meet at ten in the hall. No wait, at eleven.",
                "Then we go for lunch."
            ]
        );
    }

    #[test]
    fn selected_text_keeps_its_lines_and_the_space_around_it() {
        let mut seen = Vec::new();
        let raw = "  hi um priya thanks \n\n\nthings to buy:\n- milk\n- lemons\n";
        let (text, outcome) = clean(raw, true, |piece| {
            seen.push(piece.to_owned());
            loud(piece)
        });
        assert_eq!(outcome, "used");
        assert_eq!(text.split('\n').count(), raw.split('\n').count());
        assert!(text.starts_with("  HI UM PRIYA THANKS \n\n\n"), "{text}");
        assert!(text.ends_with("- MILK\n- LEMONS\n"), "{text}");
        assert_eq!(seen.len(), 2);
    }

    #[test]
    fn lines_that_a_model_joins_are_cleaned_one_by_one() {
        let raw = "can we meet on thursday\nthanks\nRavi";
        let (text, _) = clean(raw, true, |piece| {
            (piece.replace('\n', " ").to_uppercase(), Outcome::Used)
        });
        assert_eq!(text, "CAN WE MEET ON THURSDAY\nthanks\nRavi");
        let list = "  - call the dentist on monday\n  - milk";
        let bare = |piece: &str| (piece.replace("- ", ""), Outcome::Used);
        assert_eq!(
            clean(list, true, bare),
            (list.into(), "guard_rejected".into())
        );
        let broken = |piece: &str| (piece.replace("the ", "the\n"), Outcome::Used);
        let (text, outcome) = clean("call the dentist", true, broken);
        assert_eq!(
            (text.as_str(), outcome.as_str()),
            ("call the dentist", "guard_rejected")
        );
    }

    #[test]
    fn lines_that_are_refused_together_are_cleaned_one_by_one() {
        let raw = "we meet at the station\nनमस्ते दुनिया हम कल मिलते हैं\nthanks";
        let cleaned = "WE MEET AT THE STATION\nनमस्ते दुनिया हम कल मिलते हैं\nthanks";
        // The outcome of the lines together, and of the first line alone.
        let model = |together: Outcome, alone: Outcome| {
            move |piece: &str| match (piece.contains('\n'), piece.starts_with("we")) {
                (true, _) => (piece.to_owned(), together),
                (_, true) if alone != Outcome::Used => (piece.to_owned(), alone),
                _ => loud(piece),
            }
        };
        let refused = Outcome::GuardRejected;
        let (text, outcome) = clean(raw, true, model(refused, Outcome::Used));
        assert_eq!((text.as_str(), outcome.as_str()), (cleaned, "used"));
        let (text, outcome, parts) = in_parts(raw, model(refused, Outcome::Used));
        assert_eq!((text.as_str(), outcome.as_str()), (cleaned, "used"));
        assert_eq!(parts[0].2, "used");
        // Selected text is still cleaned whole or not at all, and other failures end the work.
        let (text, outcome) = clean(raw, true, model(refused, refused));
        assert_eq!((text.as_str(), outcome.as_str()), (raw, "guard_rejected"));
        for failure in [Outcome::Timeout, Outcome::Error, Outcome::Unavailable] {
            let mut calls = 0;
            let (text, outcome) = clean(raw, true, |piece| {
                calls += 1;
                (piece.to_owned(), failure)
            });
            assert_eq!((text.as_str(), outcome.as_str()), (raw, failure.key()));
            assert_eq!(calls, 1);
        }
        // No line is long enough to go alone.
        let short = clean("thanks\nRavi", true, model(refused, Outcome::Used));
        assert_eq!(short, ("thanks\nRavi".into(), "guard_rejected".into()));
    }

    #[test]
    fn selected_text_that_was_not_cleaned_comes_back_as_it_was() {
        let raw = " um the first part is here\n\nand the second part is here ";
        for outcome in [
            Outcome::Unavailable,
            Outcome::Timeout,
            Outcome::Error,
            Outcome::GuardRejected,
        ] {
            let (text, seen) = clean(raw, true, |piece| (piece.to_owned(), outcome));
            assert_eq!((text.as_str(), seen.as_str()), (raw, outcome.key()));
        }
        let mut calls = 0;
        let (text, outcome) = clean(raw, true, |piece| {
            calls += 1;
            if calls == 1 {
                loud(piece)
            } else {
                (piece.to_owned(), Outcome::Timeout)
            }
        });
        assert_eq!((text.as_str(), outcome.as_str()), (raw, "timeout"));
        assert!(clean_pieces(" \n", &options(true), |_| unreachable!()).is_err());
    }

    #[test]
    fn one_rejected_piece_keeps_the_whole_selected_text() {
        let raw = "the first part is here\n\nthe second part is here\n\nthe third part is here";
        let mut calls = 0;
        let (text, outcome) = clean(raw, true, |piece| {
            calls += 1;
            if calls == 2 {
                (piece.to_owned(), Outcome::GuardRejected)
            } else {
                loud(piece)
            }
        });
        assert_eq!((text.as_str(), outcome.as_str()), (raw, "guard_rejected"));
        assert_eq!(calls, 2, "the third part would be cleaned for nothing");
    }

    #[test]
    fn selected_text_is_used_only_when_it_has_words_of_the_model() {
        // No line is long enough for the model.
        let short = "shopping\n  milk\n  eggs";
        let seen = clean_pieces(short, &options(true), |_| unreachable!()).unwrap();
        assert_eq!((seen.text.as_str(), seen.outcome.as_str()), (short, "off"));
        // The model joins the lines, and each of them is too short alone.
        let joined = |piece: &str| (piece.replace('\n', " "), Outcome::Used);
        let (text, outcome) = clean("thanks\nRavi", true, joined);
        assert_eq!((text.as_str(), outcome.as_str()), ("thanks\nRavi", "off"));
    }

    #[derive(Default)]
    struct Seen(std::sync::Mutex<(u32, Vec<CleanupPart>)>);

    impl CleanupParts for Seen {
        fn begin(&self, count: u32) {
            crate::lock(&self.0).0 = count;
        }

        fn done(&self, part: CleanupPart) {
            crate::lock(&self.0).1.push(part);
        }
    }

    /// The whole text, its outcome, and each part as it was, as it is now and its outcome.
    type Parts = (String, String, Vec<(String, String, String)>);

    fn in_parts(raw: &str, mut model: impl FnMut(&str) -> (String, Outcome)) -> Parts {
        let seen = Seen::default();
        let run = |piece: &str| {
            let (text, outcome) = model(piece);
            Ok(result(text, outcome))
        };
        let done = clean_parts(raw, run, || false, &seen).unwrap();
        let (count, parts) = seen.0.into_inner().unwrap();
        assert_eq!(count as usize, parts.len());
        let joined = |of: fn(&CleanupPart) -> &str| parts.iter().map(of).collect::<String>();
        assert_eq!(joined(|part| &part.original), raw, "no character is lost");
        assert_eq!(joined(|part| &part.text), done.text);
        let parts = parts
            .into_iter()
            .map(|part| (part.original, part.text, part.outcome))
            .collect();
        (done.text, done.outcome, parts)
    }

    #[test]
    fn parts_end_at_blank_lines_lines_and_sentences_and_lose_nothing() {
        assert_eq!(
            split("\n  hi priya\n\n\nthings to buy:\n- milk\n\n"),
            ["\n  hi priya\n\n\n", "things to buy:\n- milk\n\n"]
        );
        let item = format!("- {}\n", "word ".repeat(28));
        let list = item.repeat(6);
        assert_eq!(split(&list), [item.repeat(2).as_str(); 3]);
        let long = format!("  {} \nthe next line\n", "We meet at ten. ".repeat(80));
        let parts = split(&long);
        assert_eq!(parts.concat(), long);
        assert!(parts.len() > 3);
        assert!(
            parts
                .iter()
                .all(|part| part.trim().chars().count() <= PART_CHARS)
        );
        assert!(parts[1].starts_with("We meet") && parts[1].ends_with("ten. "));
        for raw in [
            "a",
            " a ",
            "\r\na\r\n\r\nb",
            &"x".repeat(1000),
            &"é ".repeat(700),
        ] {
            assert_eq!(split(raw).concat(), *raw);
        }
    }

    #[test]
    fn a_part_that_fails_keeps_its_words_and_the_others_go_on() {
        let raw = "the first part\n\nthe second part\n\nthe third part\n\nthe fourth part";
        for outcome in [Outcome::GuardRejected, Outcome::Timeout, Outcome::Error] {
            let mut calls = 0;
            let (text, whole, parts) = in_parts(raw, |piece| {
                calls += 1;
                if calls == 2 {
                    (piece.to_owned(), outcome)
                } else {
                    loud(piece)
                }
            });
            assert_eq!(whole, "used");
            assert_eq!(
                text,
                "THE FIRST PART\n\nthe second part\n\nTHE THIRD PART\n\nTHE FOURTH PART"
            );
            let outcomes: Vec<&str> = parts.iter().map(|part| part.2.as_str()).collect();
            assert_eq!(outcomes, ["used", outcome.key(), "used", "used"]);
        }
    }

    #[test]
    fn a_model_that_is_gone_or_fails_twice_in_a_row_gets_no_more_parts() {
        let raw = "the first part\n\nthe second part\n\nthe third part\n\nthe fourth part";
        for (outcome, most) in [
            (Outcome::Unavailable, 1),
            (Outcome::Timeout, 2),
            (Outcome::Error, 2),
            (Outcome::GuardRejected, 4),
        ] {
            let mut calls = 0;
            let (text, whole, parts) = in_parts(raw, |piece| {
                calls += 1;
                (piece.to_owned(), outcome)
            });
            assert_eq!((text.as_str(), whole.as_str()), (raw, outcome.key()));
            assert_eq!((calls, parts.len()), (most, 4));
            assert!(parts.iter().all(|part| part.2 == outcome.key()));
        }
    }

    #[test]
    fn a_model_that_stops_inside_a_part_leaves_that_part_as_it_was() {
        // Lines that start with a space are cleaned one by one.
        let raw = "- call the dentist today\n  - ask about the bill too\n\nthe second part";
        let mut calls = 0;
        let (_, _, parts) = in_parts(raw, |piece| {
            calls += 1;
            if calls == 2 {
                (piece.to_owned(), Outcome::Timeout)
            } else {
                loud(piece)
            }
        });
        assert_eq!(parts[0].0, parts[0].1);
        assert_eq!(parts[0].2, "timeout");
        assert_eq!(parts[1].1, "THE SECOND PART");
    }

    #[test]
    fn pre_cancelled_selection_skips_the_first_part() {
        let seen = Seen::default();
        let done = clean_parts("hello", |_| unreachable!(), || true, &seen).unwrap();
        assert_eq!(done.outcome, "timeout");
        assert_eq!(done.text, "hello");
        assert!(seen.0.into_inner().unwrap().1.is_empty());
    }

    #[test]
    fn a_cancel_keeps_the_finished_parts_and_reports_no_more() {
        let raw = "the first part\n\nthe second part\n\nthe third part";
        let seen = Seen::default();
        let calls = std::cell::Cell::new(0);
        let model = |piece: &str| {
            calls.set(calls.get() + 1);
            Ok(result(piece.to_uppercase(), Outcome::Used))
        };
        let done = clean_parts(raw, model, || calls.get() == 2, &seen).unwrap();
        assert_eq!(calls.get(), 2);
        assert_eq!(
            done.text,
            "THE FIRST PART\n\nthe second part\n\nthe third part"
        );
        let (count, parts) = seen.0.into_inner().unwrap();
        assert_eq!((count, parts.len()), (3, 1));
        let nothing = clean_parts(" \n", |_| unreachable!(), || false, &Seen::default());
        assert!(nothing.is_err());
    }

    #[test]
    fn a_number_in_a_sentence_is_no_list_mark() {
        let dollars = |_: &str| ("$100 is what I paid.".to_owned(), Outcome::Used);
        let (text, outcome) = clean("100 dollars is what i paid", true, dollars);
        assert_eq!(
            (text.as_str(), outcome.as_str()),
            ("$100 is what I paid.", "used")
        );
        for item in ["1. call the dentist today", "(2) call the dentist today"] {
            let bare = |_: &str| ("Call the dentist today.".to_owned(), Outcome::Used);
            assert_eq!(
                clean(item, true, bare),
                (item.to_owned(), "guard_rejected".into())
            );
        }
        // Also when the items are cleaned together.
        let list = "- milk\n- eggs";
        let bare = |piece: &str| (piece.replace("- ", ""), Outcome::Used);
        assert_eq!(clean(list, true, bare).0, list);
    }
}
