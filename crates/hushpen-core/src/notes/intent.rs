//! Tells a dictation that goes to the cursor from one that is kept as a note, a to-do, or a
//! reminder.
//!
//! A wrong "note" takes the user's words away from the app they type in, so the rules lean one
//! way: only a dictation that *starts* with a command such as "Note to self" can be a note, and
//! a command that also reads as ordinary prose ("Take a note of the exits") scores under every
//! default threshold. An unsure command is typed, and the app may offer to keep it as a
//! note too. A model that is already loaded can drop that offer ([`question`]); it never takes
//! words away.

/// What the text is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Note,
    Todo,
    Reminder,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Note, Kind::Todo, Kind::Reminder];

    /// The value stored with a note.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Note => "note",
            Kind::Todo => "todo",
            Kind::Reminder => "reminder",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }
}

/// How sure the rules must be, as the user picks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sensitivity {
    /// Every dictation goes to the cursor.
    Off,
    /// Only a command that nobody types as prose: "Note to self, …", "New note: …".
    #[default]
    Careful,
    /// Also a command without a pause after it: "Take a note buy milk".
    Balanced,
    /// Also "Remind me to …", which people do write to each other.
    Eager,
}

impl Sensitivity {
    /// The setting values, in the order the menu shows them.
    pub const KEYS: &'static [&'static str] = &["off", "careful", "balanced", "eager"];

    /// An unknown value reads as the default.
    pub fn from_key(key: &str) -> Self {
        match key {
            "off" => Self::Off,
            "balanced" => Self::Balanced,
            "eager" => Self::Eager,
            _ => Self::Careful,
        }
    }

    fn threshold(self) -> f32 {
        match self {
            // No confidence reaches it.
            Self::Off => 2.0,
            Self::Careful => 0.9,
            Self::Balanced => 0.7,
            Self::Eager => 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    /// The least confidence that makes a note, from 0 to 1. Over 1 turns the detection off.
    pub threshold: f32,
}

impl From<Sensitivity> for Config {
    fn from(sensitivity: Sensitivity) -> Self {
        Self {
            threshold: sensitivity.threshold(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Sensitivity::default().into()
    }
}

/// What the rules found.
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    /// The words go to the cursor. `unsure` holds a command that scored under the threshold,
    /// which the app can offer to keep as a note too.
    Dictation {
        unsure: Option<Capture>,
    },
    Capture(Capture),
}

impl Decision {
    pub fn capture(self) -> Option<Capture> {
        match self {
            Decision::Capture(capture) => Some(capture),
            Decision::Dictation { .. } => None,
        }
    }
}

/// A command and the words after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Capture {
    pub kind: Kind,
    /// From 0 to 1.
    pub confidence: f32,
    /// The text without the command, ready to store.
    pub body: String,
}

/// A command said to Hushpen by name leaves no doubt.
const ADDRESSED: f32 = 1.0;
/// The command ends with a pause, which speech models write as punctuation.
const PAUSED: f32 = 0.95;
/// The command runs into the next word.
const RUN_ON: f32 = 0.75;
/// The command is also a common sentence.
const COMMON: f32 = 0.55;
/// The command goes on as prose, such as "take a note of the exits".
const PROSE: f32 = 0.2;

/// Below this an unsure command is not worth a question to a model.
const WORTH_ASKING: f32 = 0.5;

/// How a command reads when the next word follows it without a pause.
#[derive(Clone, Copy, PartialEq)]
enum Reads {
    /// Nobody starts a normal sentence like this.
    Command,
    /// People write this to each other too, so a pause does not settle it either.
    Request,
    /// The words are ordinary prose unless a pause follows.
    Prose,
}

struct Command {
    words: &'static [&'static str],
    kind: Kind,
    reads: Reads,
}

const fn command(words: &'static [&'static str], kind: Kind, reads: Reads) -> Command {
    Command { words, kind, reads }
}

/// A longer command comes before a shorter one with the same start.
const COMMANDS: &[Command] = &[
    command(&["note", "to", "self"], Kind::Note, Reads::Command),
    command(&["take", "a", "voice", "note"], Kind::Note, Reads::Command),
    command(&["new", "voice", "note"], Kind::Note, Reads::Prose),
    command(&["take", "a", "note"], Kind::Note, Reads::Command),
    command(&["take", "note"], Kind::Note, Reads::Prose),
    command(&["make", "a", "note"], Kind::Note, Reads::Command),
    command(&["create", "a", "note"], Kind::Note, Reads::Command),
    command(&["add", "a", "note"], Kind::Note, Reads::Prose),
    command(&["save", "a", "note"], Kind::Note, Reads::Command),
    command(
        &["save", "this", "as", "a", "note"],
        Kind::Note,
        Reads::Command,
    ),
    command(&["save", "as", "a", "note"], Kind::Note, Reads::Command),
    command(&["new", "note"], Kind::Note, Reads::Prose),
    command(
        &["add", "to", "my", "to-do", "list"],
        Kind::Todo,
        Reads::Command,
    ),
    command(&["add", "a", "to-do"], Kind::Todo, Reads::Prose),
    command(&["new", "to-do"], Kind::Todo, Reads::Prose),
    command(&["add", "a", "task"], Kind::Todo, Reads::Prose),
    command(&["new", "task"], Kind::Todo, Reads::Prose),
    command(&["set", "a", "reminder"], Kind::Reminder, Reads::Request),
    command(&["add", "a", "reminder"], Kind::Reminder, Reads::Request),
    command(&["create", "a", "reminder"], Kind::Reminder, Reads::Request),
    command(&["new", "reminder"], Kind::Reminder, Reads::Prose),
    command(&["remind", "me"], Kind::Reminder, Reads::Request),
];

/// Words that turn a command into the subject or the verb of a normal sentence: "Note to self
/// is a great title", "Take a note of the exits", "New note from the doctor".
const PROSE_NEXT: &[&str] = &[
    "about", "after", "and", "app", "are", "as", "at", "because", "before", "book", "by", "can",
    "card", "could", "did", "does", "feature", "for", "from", "function", "had", "has", "have",
    "if", "in", "into", "is", "isn't", "list", "of", "on", "or", "pad", "page", "should", "so",
    "taker", "taking", "than", "then", "to", "was", "wasn't", "were", "when", "which", "while",
    "who", "will", "with", "would",
];

/// After "a reminder to", these start a place and not a thing to do: "add a reminder to the
/// calendar entry".
const PLACE_NEXT: &[&str] = &[
    "a", "all", "an", "each", "every", "her", "his", "it", "my", "our", "that", "the", "their",
    "them", "this", "your",
];

/// Words before the command that do not change it.
const LEAD_INS: &[&str] = &["okay", "ok", "so", "um", "uh", "please", "hey", "alright"];

struct Word<'a> {
    /// Lower case, straight apostrophes, no marks around it.
    key: String,
    /// The marks between this word and the next one.
    after: &'a str,
    start: usize,
    end: usize,
}

fn words(text: &str) -> Vec<Word<'_>> {
    let in_word = |text: &str, at: usize, c: char| {
        c.is_alphanumeric()
            || matches!(c, '\'' | '’' | '-')
                && at > 0
                && text[..at]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
                && text[at + c.len_utf8()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric)
    };
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut open = None;
    for (at, c) in text.char_indices() {
        match (in_word(text, at, c), open) {
            (true, None) => open = Some(at),
            (false, Some(start)) => {
                spans.push((start, at));
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        spans.push((start, text.len()));
    }
    let ends: Vec<usize> = spans
        .iter()
        .skip(1)
        .map(|(start, _)| *start)
        .chain([text.len()])
        .collect();
    let mut words: Vec<Word<'_>> = Vec::with_capacity(spans.len());
    for ((start, end), next) in spans.into_iter().zip(ends) {
        let key = text[start..end].replace('’', "'").to_lowercase();
        // Speech models write "to-do", "to do", and "todo" for the same words.
        let joins = key == "do"
            && words
                .last()
                .is_some_and(|word| word.key == "to" && word.after.trim().is_empty());
        if joins && let Some(word) = words.last_mut() {
            word.key = "to-do".to_owned();
            word.after = &text[end..next];
            word.end = end;
            continue;
        }
        words.push(Word {
            key: if key == "todo" {
                "to-do".to_owned()
            } else {
                key
            },
            after: &text[end..next],
            start,
            end,
        });
    }
    words
}

fn paused(marks: &str) -> bool {
    marks.contains(['.', ',', ':', ';', '!', '\n', '—', '–', '…']) || marks.trim() == "-"
}

/// How many words the start of the text spends on lead-ins, and whether it names Hushpen.
fn lead_in(words: &[Word<'_>]) -> (usize, bool) {
    let mut at = 0;
    while at < 3
        && words
            .get(at)
            .is_some_and(|w| LEAD_INS.contains(&w.key.as_str()))
    {
        at += 1;
    }
    let key = |at: usize| words.get(at).map(|word| word.key.as_str());
    match (key(at), key(at + 1)) {
        (Some("hushpen"), _) => (at + 1, true),
        (Some("hush"), Some("pen")) => (at + 2, true),
        _ => (at, false),
    }
}

/// Whether the commands exist in this language. In any other, every dictation goes to the
/// cursor, and the caller does not ask [`classify`].
pub fn has_commands(language: &str) -> bool {
    let code = language.split(['-', '_']).next().unwrap_or_default();
    code.eq_ignore_ascii_case("en")
}

/// Decides what a finished dictation is. `text` is the transcript after the rule cleanup, or
/// before it: both work.
pub fn classify(text: &str, config: Config) -> Decision {
    let Some(capture) = find(text) else {
        return Decision::Dictation { unsure: None };
    };
    if capture.confidence >= config.threshold {
        Decision::Capture(capture)
    } else {
        // Off means off: nothing is left to offer.
        let ask = config.threshold <= 1.0 && capture.confidence >= WORTH_ASKING;
        Decision::Dictation {
            unsure: ask.then_some(capture),
        }
    }
}

fn find(text: &str) -> Option<Capture> {
    let words = words(text);
    let (mut start, addressed) = lead_in(&words);
    if addressed {
        // "Hushpen, please take a note": the words between do not matter either.
        while words
            .get(start)
            .is_some_and(|word| LEAD_INS.contains(&word.key.as_str()))
        {
            start += 1;
        }
    }
    let rest = &words[start..];
    if let Some(found) = add_to_list(text, rest, addressed) {
        return Some(found);
    }
    let command = COMMANDS.iter().find(|command| {
        rest.len() > command.words.len()
            && command
                .words
                .iter()
                .zip(rest)
                .all(|(wanted, word)| *wanted == word.key)
    })?;
    let last = &rest[command.words.len() - 1];
    // "Take a. Note the exits": a pause inside the command means it is none.
    if rest[..command.words.len() - 1]
        .iter()
        .any(|word| paused(word.after))
    {
        return None;
    }
    let next = &rest[command.words.len()];
    let pause = paused(last.after);
    let prose = PROSE_NEXT.contains(&next.key.as_str());
    let place = next.key == "to"
        && rest
            .get(command.words.len() + 1)
            .is_some_and(|word| PLACE_NEXT.contains(&word.key.as_str()));
    let confidence = match (addressed, pause, command.reads) {
        (true, _, _) => ADDRESSED,
        _ if place => PROSE,
        // A question to somebody: "Take a note, will you?"
        _ if text.trim_end().ends_with('?') => PROSE,
        (_, _, Reads::Request) => COMMON,
        (_, true, _) => PAUSED,
        (_, false, Reads::Command) if !prose && next.key != "that" => RUN_ON,
        // "Make a note that the office is closed" is a command and an email.
        (_, false, Reads::Command) if next.key == "that" => COMMON,
        _ => PROSE,
    };
    let skipped = match command.kind {
        // "Remind me to call Ana": the reminder is "call Ana".
        Kind::Reminder => matches!(next.key.as_str(), "to" | "that"),
        // "Hushpen, make a note that …" and "… a note of …".
        _ => matches!(next.key.as_str(), "that" | "of"),
    };
    let first = command.words.len() + usize::from(skipped && !pause);
    let (before, first) = (&rest[first - 1], rest.get(first)?);
    // An opening mark such as "¿" or "$" belongs to the first word.
    let marks = before.after.rsplit(char::is_whitespace).next();
    let marks = marks.filter(|marks| marks.len() < before.after.len());
    let body_from = first.start - marks.map_or(0, str::len);
    Some(Capture {
        kind: command.kind,
        confidence,
        body: tidy_body(&text[body_from..])?,
    })
}

/// "Add oat milk to my to-do list."
fn add_to_list(text: &str, words: &[Word<'_>], addressed: bool) -> Option<Capture> {
    const TAIL: [&str; 4] = ["to", "my", "to-do", "list"];
    let cut = words.len().checked_sub(TAIL.len())?;
    if cut < 2
        || words[0].key != "add"
        || !words[cut..].iter().zip(TAIL).all(|(word, want)| word.key == want)
        // One command, not the end of a longer text.
        || words[..words.len() - 1]
            .iter()
            .any(|word| word.after.contains(['.', '!', '?', '\n']))
        || text.trim_end().ends_with('?')
    {
        return None;
    }
    // The item can start or end with symbols outside the word spans, as in "$50" or "C++".
    let item = text[words[0].end..words[cut].start]
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ':'));
    Some(Capture {
        kind: Kind::Todo,
        confidence: if addressed { ADDRESSED } else { PAUSED },
        body: tidy_body(item)?,
    })
}

/// The words of the note with a capital first letter, or `None` without any.
fn tidy_body(text: &str) -> Option<String> {
    let text = text.trim();
    let mut chars = text.chars();
    let first = chars.next()?;
    text.chars()
        .any(char::is_alphanumeric)
        .then(|| first.to_uppercase().chain(chars).collect())
}

/// What a model said about an unsure command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Note,
    Dictation,
}

/// The instruction for a model that follows instructions; the dictated text goes with it. Its
/// answer goes to [`Verdict::parse`].
pub const QUESTION: &str = "Replace the dictated text by one word. Write NOTE when the person \
asks their own computer to save a note, a to-do, or a reminder for themselves. Write TEXT when \
the words are a message or a document meant for the app they type in, or when you are not sure.";

impl Verdict {
    /// `None` for anything but the one word, so a model that rambles or fails changes nothing.
    pub fn parse(answer: &str) -> Option<Self> {
        let word = answer
            .trim()
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_ascii_uppercase();
        match word.as_str() {
            "NOTE" => Some(Self::Note),
            "TEXT" => Some(Self::Dictation),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
