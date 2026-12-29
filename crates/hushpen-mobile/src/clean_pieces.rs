//! Long and selected text on its way through a cleanup model. A model reads and writes about 2000
//! tokens at once, so a long text goes to it in pieces, as on a computer.

use crate::system_llm::result;
use crate::{CleanupOptions, CleanupResult, MobileError};
use hushpen_core::cleanup::{outcome::Outcome, pieces::pieces};

/// The longest text one job gets, as on a computer: near 350 tokens of English.
const PIECE_CHARS: usize = 1500;
/// A line with fewer words is a name, an item or a greeting. Alone, it only gains a period.
const LINE_WORDS: usize = 4;

/// Runs the rules over dictated `raw`, then `model` over each piece. `model` gives the text it was given
/// back with every outcome but `used`.
pub(crate) fn clean_pieces(
    raw: &str,
    options: &CleanupOptions,
    model: impl FnMut(&str) -> Result<CleanupResult, MobileError>,
) -> Result<CleanupResult, MobileError> {
    let mut run = Run {
        model,
        used: false,
        failed: None,
        stopped: false,
    };
    if options.selected_text {
        return run.selected(raw);
    }
    let rule = options.rule_text(raw)?;
    if rule.is_empty() {
        return Ok(result(rule, Outcome::Off));
    }
    let text = run.text(&rule)?;
    Ok(CleanupResult {
        text,
        outcome: run.outcome(),
    })
}

struct Run<M> {
    model: M,
    used: bool,
    failed: Option<String>,
    /// After a timeout or a crash the next piece would only fail the same way.
    stopped: bool,
}

impl<M: FnMut(&str) -> Result<CleanupResult, MobileError>> Run<M> {
    fn outcome(self) -> String {
        match self.failed {
            Some(outcome) if !self.used => outcome,
            _ => Outcome::Used.key().into(),
        }
    }

    /// `rule` after the model. A piece that the model fails stays as it is.
    fn text(&mut self, rule: &str) -> Result<String, MobileError> {
        let mut text = String::with_capacity(rule.len());
        for (piece, gap) in pieces(rule, PIECE_CHARS) {
            if self.stopped {
                text.push_str(piece);
            } else {
                let done = (self.model)(piece)?;
                if done.outcome == Outcome::Used.key() {
                    self.used = true;
                } else {
                    self.stopped = done.outcome != Outcome::GuardRejected.key();
                    self.failed.get_or_insert(done.outcome);
                }
                text.push_str(&done.text);
            }
            text.push_str(gap);
        }
        Ok(text)
    }

    /// Text that a person selected goes back over the same place, so its line breaks and the space
    /// around it stay. It is cleaned whole or not at all: a half would look finished.
    fn selected(mut self, raw: &str) -> Result<CleanupResult, MobileError> {
        if raw.trim().is_empty() {
            return Err(MobileError::invalid("there is no text"));
        }
        if raw.len() > 1024 * 1024 {
            return Err(MobileError::invalid("cleanup text exceeds 1 MiB"));
        }
        let lines: Vec<&str> = raw.split('\n').collect();
        let mut out: Vec<String> = Vec::with_capacity(lines.len());
        for block in lines.chunk_by(|a, b| a.trim().is_empty() == b.trim().is_empty()) {
            self.block(block, &mut out)?;
        }
        if self.stopped {
            return Ok(CleanupResult {
                text: raw.to_owned(),
                outcome: self
                    .failed
                    .unwrap_or_else(|| Outcome::Error.key().to_owned()),
            });
        }
        Ok(CleanupResult {
            text: out.join("\n"),
            outcome: self.outcome(),
        })
    }

    /// Lines without a blank one between them. They are cleaned together, because a model reads a
    /// list better than its items, and one by one when the lines do not come back.
    fn block(&mut self, lines: &[&str], out: &mut Vec<String>) -> Result<(), MobileError> {
        if lines[0].trim().is_empty() {
            out.extend(lines.iter().map(|&line| line.to_owned()));
            return Ok(());
        }
        let nested = lines[1..].iter().any(|line| line.starts_with([' ', '\t']));
        if lines.len() > 1 && !nested {
            let cleaned = self.part(&lines.join("\n"))?;
            let cleaned: Vec<&str> = cleaned.split('\n').collect();
            if cleaned.len() == lines.len() && cleaned.iter().all(|line| !line.trim().is_empty()) {
                out.extend(cleaned.into_iter().map(str::to_owned));
                return Ok(());
            }
        }
        for &line in lines {
            let few = lines.len() > 1 && line.split_whitespace().count() < LINE_WORDS;
            let cleaned = if few {
                line.to_owned()
            } else {
                self.part(line)?
            };
            // A model can also drop the dash or the number of a list item.
            let mark = line.split_whitespace().next().unwrap_or_default();
            let lost = !mark.contains(char::is_alphabetic) && !cleaned.trim().starts_with(mark);
            out.push(if lost || cleaned.contains('\n') {
                line.to_owned()
            } else {
                cleaned
            });
        }
        Ok(())
    }

    /// `text` after the model, with the space around it. The rules are for speech: they would put
    /// all lines into one, and a period behind each item of a list.
    fn part(&mut self, text: &str) -> Result<String, MobileError> {
        let cleaned = self.text(text.trim())?;
        let start = text.len() - text.trim_start().len();
        let end = text.trim_end().len();
        Ok(format!("{}{cleaned}{}", &text[..start], &text[end..]))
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
        assert_eq!(clean(list, true, bare).0, list);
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
}
