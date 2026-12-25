//! Puts the two sides of a recorded call together: who said what, in order.
//!
//! The microphone is one side and the sound of the computer the other, so "You" and "Other person" are
//! known before any voice is compared.

use crate::speakers::{Span, Turn, default_name, label};

/// A line of a transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub span: Span,
    pub text: String,
}

/// What one person said without a break.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub span: Span,
    pub speaker: usize,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    pub said: Vec<Said>,
    /// The speakers that say something, with the name each has until the user gives one.
    pub speakers: Vec<(usize, String)>,
}

/// The user, in a recording with two sides.
pub const YOU: usize = 0;

/// How far the echo of a line can be from the line itself.
const ECHO_MS: u64 = 1_000;
/// The share of the words of a line that has to come back for an echo.
const ECHO_WORDS: f32 = 0.8;
/// A longer pause starts a new paragraph of the same person.
const PAUSE_MS: u64 = 3_000;
/// A paragraph ends at the next line after this long.
const PARAGRAPH_MS: u64 = 60_000;

/// The script of a call. `voices` are the speakers of the other side. `louder` tells whether
/// the computer was louder than the microphone in a span.
pub fn of_call(
    you: Vec<Line>,
    them: Vec<Line>,
    voices: &[Turn],
    mut louder: impl FnMut(Span) -> bool,
) -> Script {
    let mut lines: Vec<(Line, usize)> = you
        .into_iter()
        .filter(|line| !(echoes(line, &them) && louder(line.span)))
        .map(|line| (line, YOU))
        .collect();
    let single = distinct(voices) < 2;
    let who = speakers_of(&them, voices);
    lines.extend(them.into_iter().zip(who).map(|(line, who)| (line, who + 1)));
    script(lines, |speaker| match speaker {
        YOU => "You".to_owned(),
        _ if single => "Other person".to_owned(),
        speaker => default_name(speaker - 1),
    })
}

/// The script of a recording with the microphone only, such as people in one room.
pub fn of_room(lines: Vec<Line>, voices: &[Turn]) -> Script {
    let who = speakers_of(&lines, voices);
    script(lines.into_iter().zip(who).collect(), default_name)
}

fn distinct(voices: &[Turn]) -> usize {
    let mut seen: Vec<usize> = voices.iter().map(|turn| turn.speaker).collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

fn speakers_of(lines: &[Line], voices: &[Turn]) -> Vec<usize> {
    let spans: Vec<Span> = lines.iter().map(|line| line.span).collect();
    label(&spans, voices)
        .into_iter()
        .map(|speaker| speaker.unwrap_or(0))
        .collect()
}

/// Whether the speakers of the computer reached the microphone: the same words, at the same
/// time.
fn echoes(line: &Line, them: &[Line]) -> bool {
    let near = Span::new(
        line.span.start_ms.saturating_sub(ECHO_MS),
        line.span.end_ms + ECHO_MS,
    );
    let mut heard: Vec<String> = them
        .iter()
        .filter(|other| other.span.start_ms < near.end_ms && near.start_ms < other.span.end_ms)
        .flat_map(|other| words(&other.text))
        .collect();
    let said: Vec<String> = words(&line.text).collect();
    let same = said
        .iter()
        .filter(|word| {
            let at = heard.iter().position(|other| other == *word);
            at.map(|at| heard.swap_remove(at)).is_some()
        })
        .count();
    !said.is_empty() && same as f32 >= said.len() as f32 * ECHO_WORDS
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

fn script(mut lines: Vec<(Line, usize)>, name: impl Fn(usize) -> String) -> Script {
    lines.retain(|(line, _)| !line.text.trim().is_empty());
    lines.sort_by_key(|(line, speaker)| (line.span.start_ms, *speaker));
    let mut said: Vec<Said> = Vec::new();
    for (line, speaker) in lines {
        let text = line.text.trim();
        match said.last_mut() {
            Some(last)
                if last.speaker == speaker
                    && line.span.start_ms < last.span.end_ms + PAUSE_MS
                    && last.span.len_ms() < PARAGRAPH_MS =>
            {
                last.text.push(' ');
                last.text.push_str(text);
                last.span.end_ms = last.span.end_ms.max(line.span.end_ms);
            }
            _ => said.push(Said {
                span: line.span,
                speaker,
                text: text.to_owned(),
            }),
        }
    }
    let mut speakers: Vec<usize> = said.iter().map(|said| said.speaker).collect();
    speakers.sort_unstable();
    speakers.dedup();
    let speakers = speakers.into_iter().map(|n| (n, name(n))).collect();
    Script { said, speakers }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: u64, end: u64, text: &str) -> Line {
        Line {
            span: Span::new(start, end),
            text: text.to_owned(),
        }
    }

    fn turn(start: u64, end: u64, speaker: usize) -> Turn {
        Turn {
            span: Span::new(start, end),
            speaker,
        }
    }

    fn told(script: &Script) -> Vec<(usize, &str)> {
        let said = script.said.iter();
        said.map(|said| (said.speaker, said.text.as_str()))
            .collect()
    }

    fn names(script: &Script) -> Vec<&str> {
        script
            .speakers
            .iter()
            .map(|(_, name)| name.as_str())
            .collect()
    }

    #[test]
    fn the_two_sides_come_out_in_order_without_any_voice_model() {
        let script = of_call(
            vec![line(0, 900, "Hi Ana."), line(4_000, 5_000, "Friday works.")],
            vec![
                line(1_200, 3_000, "Hello."),
                line(3_100, 3_900, "Is Friday fine?"),
            ],
            &[],
            |_| false,
        );
        assert_eq!(
            told(&script),
            [
                (0, "Hi Ana."),
                (1, "Hello. Is Friday fine?"),
                (0, "Friday works.")
            ]
        );
        assert_eq!(names(&script), ["You", "Other person"]);
    }

    #[test]
    fn several_voices_on_the_other_side_are_numbered() {
        let them = vec![line(0, 1_000, "One."), line(1_000, 2_000, "Two.")];
        let voices = [turn(0, 1_000, 0), turn(1_000, 2_000, 1)];
        let script = of_call(vec![line(2_500, 3_000, "Three.")], them, &voices, |_| false);
        assert_eq!(told(&script), [(1, "One."), (2, "Two."), (0, "Three.")]);
        assert_eq!(names(&script), ["You", "Speaker 1", "Speaker 2"]);
    }

    #[test]
    fn the_echo_of_the_speakers_is_said_once() {
        let them = || vec![line(1_000, 3_000, "Can you send the report today?")];
        let echo = || vec![line(1_200, 3_300, "can you send the report today")];
        let script = of_call(echo(), them(), &[], |_| true);
        assert_eq!(told(&script), [(1, "Can you send the report today?")]);
        // The user repeats the words, louder than the computer.
        assert_eq!(of_call(echo(), them(), &[], |_| false).said.len(), 2);
        // The same words much later are an answer.
        let later = vec![line(9_000, 9_900, "Can you send the report today?")];
        assert_eq!(of_call(later, them(), &[], |_| true).said.len(), 2);
        // Other words at the same time are the user talking.
        let other = vec![line(1_200, 3_300, "Sorry, I was on mute the whole time")];
        assert_eq!(of_call(other, them(), &[], |_| true).said.len(), 2);
    }

    #[test]
    fn a_long_pause_or_a_long_talk_starts_a_new_paragraph() {
        let lines = vec![line(0, 1_000, "One."), line(4_000, 5_000, "Two.")];
        assert_eq!(of_room(lines, &[]).said.len(), 2);
        let long = (0..70).map(|n| line(n * 1_000, n * 1_000 + 1_000, "On."));
        assert_eq!(of_room(long.collect(), &[]).said.len(), 2);
    }

    #[test]
    fn a_room_numbers_its_speakers_and_silence_gives_nothing() {
        let lines = vec![line(0, 1_000, "One."), line(1_000, 2_000, "Two.")];
        let script = of_room(lines, &[turn(0, 1_000, 0), turn(1_000, 2_000, 1)]);
        assert_eq!(names(&script), ["Speaker 1", "Speaker 2"]);
        assert_eq!(of_room(vec![line(0, 10, "  ")], &[]), Script::default());
        assert_eq!(of_call(vec![], vec![], &[], |_| true), Script::default());
    }
}
