//! Local, extractive meeting notes. Derive them from the saved turns each time
//! so a rename, a speaker merge or a retry cannot leave a stale copy behind.

use crate::export::iso_utc;
use crate::flow_bar::clock;
use crate::notes::structure::{action_in, after_prefix, sentences, title};
use std::collections::HashSet;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Plain,
    Markdown,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Turn {
    pub start_ms: i64,
    pub end_ms: i64,
    pub speaker: String,
    pub text: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Notes {
    pub title: String,
    pub started_at: i64,
    pub duration_ms: i64,
    pub participants: Vec<String>,
    pub summary: Vec<String>,
    pub actions: Vec<String>,
    pub decisions: Vec<String>,
    pub turns: Vec<Turn>,
}

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn time(ms: i64) -> String {
    clock(u32::try_from(ms.max(0) / 1_000).unwrap_or(u32::MAX))
}

fn follows<'a>(sentence: &'a str, markers: &[&str]) -> Option<&'a str> {
    markers
        .iter()
        .find_map(|marker| after_prefix(sentence, marker))
        .map(|rest| rest.trim_start_matches([' ', ':', '-']))
        .filter(|rest| rest.chars().any(char::is_alphanumeric))
}

impl Notes {
    pub fn new(name: &str, started_at: i64, duration_ms: i64, mut turns: Vec<Turn>) -> Self {
        turns.retain(|turn| !turn.text.trim().is_empty());
        turns.sort_by_key(|turn| turn.start_ms);
        let mut notes = Self {
            title: clean(name),
            started_at,
            duration_ms: duration_ms.max(0),
            ..Self::default()
        };
        let mut seen = HashSet::new();
        for turn in &mut turns {
            turn.start_ms = turn.start_ms.max(0);
            turn.end_ms = turn.end_ms.max(turn.start_ms);
            notes.duration_ms = notes.duration_ms.max(turn.end_ms);
            turn.speaker = clean(&turn.speaker);
            if turn.speaker.is_empty() {
                turn.speaker = "Speaker".into();
            }
            if !notes.participants.contains(&turn.speaker) {
                notes.participants.push(turn.speaker.clone());
            }
            for sentence in sentences(&turn.text) {
                let question = sentence.ends_with(['?', '？']);
                let decision = follows(
                    sentence,
                    &["we decided", "we agreed", "decision:", "decided:"],
                );
                if !question && decision.is_some() {
                    if seen.insert((0, sentence.to_lowercase())) {
                        notes.decisions.push(sentence.to_owned());
                    }
                } else if !question
                    && let Some(action) = action_in(sentence).or_else(|| {
                        follows(
                            sentence,
                            &["i'll", "i’ll", "i will", "next step:", "action:"],
                        )
                        .filter(|rest| after_prefix(rest, "not").is_none())
                        .map(|_| sentence.to_owned())
                    })
                {
                    let item = format!("{}: {action}", turn.speaker);
                    if seen.insert((1, item.to_lowercase())) {
                        notes.actions.push(item);
                    }
                } else if notes.summary.len() < 3
                    && !question
                    && sentence.split_whitespace().count() >= 3
                    && seen.insert((2, sentence.to_lowercase()))
                {
                    notes.summary.push(sentence.to_owned());
                }
            }
            turn.text = clean(&turn.text);
        }
        if notes.summary.is_empty()
            && let Some(first) = notes
                .decisions
                .first()
                .or(notes.actions.first())
                .cloned()
                .or_else(|| turns.first().map(|turn| turn.text.clone()))
        {
            notes.summary.push(first);
        }
        if notes.title.is_empty() {
            notes.title = notes
                .summary
                .first()
                .map_or_else(|| "Meeting".into(), |line| title(line));
        }
        notes.turns = turns;
        notes
    }

    pub fn render(&self, format: Format) -> String {
        let markdown = format == Format::Markdown;
        let escape = |text: &str| {
            if !markdown {
                return text.to_owned();
            }
            // Keep user names and spoken links literal in Markdown readers.
            let mut escaped = String::new();
            for ch in text.chars() {
                if "\\`*_[]<>#|~&".contains(ch) {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
            escaped
        };
        let heading = if markdown { "## " } else { "" };
        let mut out = if markdown {
            "# ".to_owned()
        } else {
            String::new()
        };
        let _ = writeln!(out, "{}\n", escape(&self.title));
        let _ = writeln!(
            out,
            "{} · {}",
            iso_utc(self.started_at),
            time(self.duration_ms)
        );
        if !self.participants.is_empty() {
            let _ = writeln!(
                out,
                "\nParticipants: {}",
                escape(&self.participants.join(", "))
            );
        }
        for (label, lines) in [
            ("Summary", &self.summary),
            ("Action items", &self.actions),
            ("Decisions", &self.decisions),
        ] {
            if lines.is_empty() {
                continue;
            }
            let _ = writeln!(out, "\n{heading}{label}\n");
            for line in lines {
                let bullet = if markdown && label == "Action items" {
                    "- [ ]"
                } else {
                    "-"
                };
                let _ = writeln!(out, "{bullet} {}", escape(line));
            }
        }
        if !self.turns.is_empty() {
            let _ = writeln!(out, "\n{heading}Transcript\n");
        }
        for turn in &self.turns {
            let who = escape(&turn.speaker);
            let at = time(turn.start_ms);
            let text = escape(&turn.text);
            if markdown {
                let _ = writeln!(out, "- [{at}] **{who}:** {text}");
            } else {
                let _ = writeln!(out, "[{at}] {who}: {text}");
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(start_ms: i64, speaker: &str, text: &str) -> Turn {
        Turn {
            start_ms,
            end_ms: start_ms + 900,
            speaker: speaker.into(),
            text: text.into(),
        }
    }

    #[test]
    fn notes_follow_the_speakers_and_keep_every_turn() {
        let notes = Notes::new(
            "",
            0,
            0,
            vec![
                turn(3_601_000, " Ana ", "I’ll send it. We agreed on Friday."),
                turn(
                    0,
                    "You",
                    "The invoice is late. Action item: check the amount.",
                ),
                turn(3_602_000, "Ana", "I’ll send it. We agreed on Friday."),
                turn(4_000, "Silent", " "),
            ],
        );
        assert_eq!(notes.title, "The invoice is late");
        assert_eq!(notes.participants, ["You", "Ana"]);
        assert_eq!(
            notes.actions,
            ["You: Check the amount", "Ana: I’ll send it."]
        );
        assert_eq!(notes.decisions, ["We agreed on Friday."]);
        let text = notes.render(Format::Plain);
        assert!(text.contains("[1:00:01] Ana: I’ll send it."));
        assert!(text.contains("1970-01-01T00:00:00"));
        assert_eq!(text.matches("I’ll send it.").count(), 3);
        assert!(
            notes
                .render(Format::Markdown)
                .contains("- [ ] You: Check the amount")
        );
    }

    #[test]
    fn questions_and_negated_promises_do_not_create_tasks() {
        let notes = Notes::new(
            "  Budget\n review ",
            0,
            1,
            vec![turn(
                0,
                "<Ana>",
                "We decided? I will not send it. We need to go? [a](b)",
            )],
        );
        assert_eq!(notes.title, "Budget review");
        assert!(notes.actions.is_empty() && notes.decisions.is_empty());
        let md = notes.render(Format::Markdown);
        assert!(md.contains(r"\<Ana\>") && md.contains(r"\[a\](b)"));
        assert_eq!(Notes::new("", 0, 0, vec![]).title, "Meeting");
    }
}
