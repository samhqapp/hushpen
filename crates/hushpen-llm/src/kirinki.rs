//! Kirinki-Edit-14M by Feanor Labs (Apache-2.0): a word tagger that cleans English transcripts.
//!
//! For each word it says: delete it, or keep it with a given case and mark. So it can remove
//! fillers, repeats and spoken corrections, and it cannot write a word the speaker did not say.
//! The chunking, the delete threshold, and the guard against large deletions follow the
//! publisher's `kirinki_edit_inference.py`.

mod net;
mod tokenizer;

use crate::backend::{
    CancelFlag, JobError, JobKind, JobOutput, JobSpec, LoadError, LoadInfo, LoadSpec, Session,
    SessionBody, SessionEnd,
};
use hushpen_core::error;
use hushpen_core::llm_protocol::JobStats;
use net::{LABELS, Net};
use std::path::Path;
use std::time::Instant;
use tokenizer::{END, START, Tokenizer};

/// Tokens of one model input, with its start and end tokens. The model was trained with it.
const SEQUENCE: usize = 192;
/// Words of one chunk of a long text.
const CHUNK_WORDS: usize = 110;
/// Words a chunk may go over [`CHUNK_WORDS`] to keep a correction with what it corrects.
const CHUNK_SLACK: usize = 25;
/// A word is deleted only when the model is at least this sure.
const DELETE_THRESHOLD: f32 = 0.65;
/// From this many letters and digits on, an answer that keeps less than half is thrown away.
const GUARDED_FROM: usize = 60;
/// A sentence that starts so corrects the one before it.
const REPAIR_STARTS: [&str; 11] = [
    "sorry",
    "actually",
    "wait",
    "no",
    "i mean",
    "well",
    "make that",
    "scratch that",
    "never mind",
    "rather",
    "oops",
];

/// Words that announce a spoken correction.
const CUES: [&str; 8] = [
    "no wait",
    "wait no",
    "actually",
    "i mean",
    "sorry",
    "make that",
    "scratch that",
    "rather",
];
const DELETE: usize = 0;
/// The label of a word the model did not see.
const KEEP: usize = 1;
const MARKS: [Option<&str>; 5] = [None, Some(""), Some(","), Some("."), Some("?")];
const END_MARKS: [char; 4] = [',', '.', '?', '!'];

/// Whether `path` names this model, such as `kirinki-edit-14m.safetensors`.
pub fn is_model(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.starts_with("kirinki-edit") && name.ends_with(".safetensors")
        })
}

/// A loaded model.
pub struct Editor {
    net: Net,
    tokenizer: Tokenizer,
}

/// The cleaned text and the number of tokens the model read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited {
    pub text: String,
    pub tokens: u32,
}

impl Editor {
    pub fn load(path: &Path, threads: usize) -> Result<Self, String> {
        Ok(Self {
            net: Net::load(path, threads)?,
            tokenizer: Tokenizer::new(),
        })
    }

    /// Cleans an English transcript. Line breaks stay. A text of one word, or one mostly in
    /// another script, comes back as it is.
    pub fn edit(&self, text: &str, cancel: &CancelFlag) -> Result<Edited, JobError> {
        let text = text.trim();
        let mut tokens = 0;
        if text.split_whitespace().nth(1).is_none() || mostly_not_latin(text) {
            return Ok(Edited {
                text: text.to_owned(),
                tokens,
            });
        }
        let mut lines = Vec::new();
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let mut kept = Vec::new();
            let mut start = 0;
            for length in chunk_lengths(&words) {
                let chunk = &words[start..start + length];
                start += length;
                let (mut labels, read) = self.labels(chunk, cancel)?;
                tokens += read;
                keep_lost_corrections(chunk, &mut labels);
                let part = apply(chunk, &labels);
                if !part.is_empty() {
                    kept.push(part);
                }
            }
            lines.push(kept.join(" "));
        }
        let mut edited = lines.join("\n").trim().to_owned();
        if edited.is_empty() || !keeps_enough(&edited, text) {
            text.clone_into(&mut edited);
        }
        Ok(Edited {
            text: edited,
            tokens,
        })
    }

    /// One label per word. A word past the model input keeps its spelling.
    fn labels(&self, words: &[&str], cancel: &CancelFlag) -> Result<(Vec<usize>, u32), JobError> {
        let (ids, firsts) = self.encode(words);
        let logits = self.net.logits(&ids, cancel).ok_or(JobError::Cancelled)?;
        let labels = firsts
            .iter()
            .map(|first| first.map_or(KEEP, |at| choose(&logits[at * LABELS..][..LABELS])))
            .collect();
        Ok((labels, ids.len() as u32))
    }

    /// The model input of `words`, and for each word the place of its first token.
    fn encode(&self, words: &[&str]) -> (Vec<u32>, Vec<Option<usize>>) {
        let mut ids = vec![START];
        let mut firsts = Vec::with_capacity(words.len());
        for word in words {
            let at = ids.len();
            if at < SEQUENCE - 1 {
                self.tokenizer.encode(word, &mut ids);
            }
            firsts.push((ids.len() > at).then_some(at));
            ids.truncate(SEQUENCE - 1);
        }
        ids.push(END);
        (ids, firsts)
    }

    /// The token ids and the raw scores of one input, to compare with the reference runtime.
    #[doc(hidden)]
    pub fn raw_scores(&self, text: &str) -> (Vec<u32>, Vec<f32>) {
        let words: Vec<&str> = text.split_whitespace().collect();
        let (ids, _) = self.encode(&words);
        let logits = self
            .net
            .logits(&ids, &CancelFlag::new())
            .unwrap_or_default();
        (ids, logits)
    }
}

/// The most likely label. An unsure delete gives way to the most likely way to keep the word.
fn choose(scores: &[f32]) -> usize {
    let mut chances = [0.0; LABELS];
    chances.copy_from_slice(scores);
    net::softmax(&mut chances);
    let best = |from: usize| {
        (from..LABELS).fold(
            from,
            |best, i| {
                if chances[i] > chances[best] { i } else { best }
            },
        )
    };
    let label = best(DELETE);
    if label == DELETE && chances[DELETE] < DELETE_THRESHOLD {
        best(KEEP)
    } else {
        label
    }
}

/// Accept a deletion only when the transcript explains it. The model sometimes drops
/// the corrected date after "no wait", a negation, or the subject of a sentence.
fn keep_lost_corrections(words: &[&str], labels: &mut [usize]) {
    let plain: Vec<String> = words
        .iter()
        .map(|word| word.trim_matches(END_MARKS).to_lowercase())
        .collect();
    let mut start = 0;
    while start < labels.len() {
        let end = start + labels[start..].iter().take_while(|l| **l == DELETE).count();
        if end == start {
            start += 1;
            continue;
        }
        let run = &plain[start..end];
        let said = run.join(" ");
        let repeated = plain[..start].ends_with(run) || plain[end..].starts_with(run);
        // A correction needs a replacement outside the deletion. Never discard a
        // whole clause just because its final word sounds like a correction cue.
        let repair = end < plain.len()
            && CUES.iter().any(|cue| {
                said == *cue
                    || said.strip_suffix(cue).is_some_and(|before| {
                        before.ends_with(' ')
                            && before.split_whitespace().count() == 1
                            && !matches!(before.trim(), "not" | "never" | "no")
                    })
            });
        if !repeated && !repair && said != "you know" {
            for (label, word) in labels[start..end].iter_mut().zip(run) {
                if !matches!(word.as_str(), "um" | "uh" | "er") {
                    *label = KEEP;
                }
            }
        }
        start = end;
    }
}

/// Writes the words as their labels say.
fn apply(words: &[&str], labels: &[usize]) -> String {
    let mut out: Vec<String> = Vec::new();
    for (word, label) in words.iter().zip(labels) {
        if *label == DELETE {
            continue;
        }
        let (case, mark) = ((label - 1) / 5, (label - 1) % 5);
        let (core, own_mark) = match word.strip_suffix(END_MARKS) {
            Some(core) => (core, &word[core.len()..]),
            None => (*word, ""),
        };
        if core.is_empty() {
            continue;
        }
        let mut written = recase(core, case);
        written.push_str(MARKS[mark].unwrap_or(own_mark));
        out.push(written);
    }
    out.join(" ")
}

/// Case 0 keeps the word, 1 starts it with a capital, 2 starts it in lower case.
fn recase(word: &str, case: usize) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let rest = chars.as_str();
    // A name such as iPhone, McDonald or NASA keeps its own spelling.
    let own = rest.chars().any(char::is_uppercase)
        || word == "I"
        || word.starts_with("I'")
        || word.starts_with("I’");
    match case {
        1 if !own => first.to_uppercase().chain(rest.chars()).collect(),
        2 if !own => first.to_lowercase().chain(rest.chars()).collect(),
        _ => word.to_owned(),
    }
}

/// The number of words of each chunk. A short text is one chunk. A long one splits between
/// sentences, and a correction stays with the sentence before it.
fn chunk_lengths(words: &[&str]) -> Vec<usize> {
    if words.len() <= CHUNK_WORDS + 5 {
        return if words.is_empty() {
            Vec::new()
        } else {
            vec![words.len()]
        };
    }
    let mut sentences = Vec::new();
    let mut start = 0;
    for (index, word) in words.iter().enumerate() {
        if word.ends_with(['.', '?', '!']) || index + 1 == words.len() {
            sentences.push(start..index + 1);
            start = index + 1;
        }
    }
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for sentence in sentences {
        let head = &words[sentence.start..sentence.end.min(sentence.start + 2)];
        match merged.last_mut() {
            Some(last)
                if starts_a_repair(head)
                    && last.len() + sentence.len() <= CHUNK_WORDS + CHUNK_SLACK =>
            {
                last.end = sentence.end;
            }
            _ => merged.push(sentence),
        }
    }
    let mut chunks = Vec::new();
    let mut held = 0;
    for sentence in merged {
        if held > 0 && held + sentence.len() > CHUNK_WORDS {
            chunks.push(held);
            held = 0;
        }
        held += sentence.len();
    }
    chunks.push(held);
    chunks
        .into_iter()
        .flat_map(|length| {
            if length <= CHUNK_WORDS + CHUNK_SLACK {
                vec![length]
            } else {
                (0..length)
                    .step_by(CHUNK_WORDS)
                    .map(|at| CHUNK_WORDS.min(length - at))
                    .collect()
            }
        })
        .collect()
}

fn starts_a_repair(head: &[&str]) -> bool {
    let head = head.join(" ").to_lowercase();
    REPAIR_STARTS.iter().any(|start| {
        head.strip_prefix(start)
            .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    })
}

fn keeps_enough(edited: &str, text: &str) -> bool {
    let count = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).count();
    let before = count(text);
    before < GUARDED_FROM || count(edited) * 2 >= before
}

/// The model knows English only and would delete much of a text in another script.
fn mostly_not_latin(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic());
    let (all, other) = letters.fold((0, 0), |(all, other), c| {
        (all + 1, other + usize::from(c > '\u{24f}'))
    });
    other * 2 > all
}

struct KirinkiSession {
    editor: Editor,
}

impl Session for KirinkiSession {
    /// `user` is the transcript. The system prompt and the token limit do not apply.
    fn run(&mut self, job: &JobSpec, cancel: &CancelFlag) -> Result<JobOutput, JobError> {
        if job.kind == JobKind::Command {
            return Err(JobError::failed(
                error::LLM_GENERATE_FAILED,
                "this model only cleans transcripts",
            ));
        }
        let edited = self.editor.edit(&job.user, cancel)?;
        Ok(JobOutput {
            text: edited.text,
            stats: JobStats {
                prompt_tokens: edited.tokens,
                new_tokens: edited.tokens,
                ..JobStats::default()
            },
        })
    }
}

/// [`crate::backend::Backend::with_session`] for this model. It runs on the CPU.
pub(crate) fn with_session(
    spec: &LoadSpec,
    body: &mut SessionBody<'_>,
) -> Result<SessionEnd, LoadError> {
    let started = Instant::now();
    let editor = Editor::load(&spec.path, spec.threads).map_err(|detail| LoadError { detail })?;
    let info = LoadInfo {
        ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        gpu: false,
    };
    Ok(body(&mut KirinkiSession { editor }, info))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keep(case: usize, mark: usize) -> usize {
        1 + case * 5 + mark
    }

    #[test]
    fn only_its_own_file_is_this_model() {
        assert!(is_model(Path::new("/m/kirinki-edit-14m.safetensors")));
        assert!(!is_model(Path::new("/m/kirinki-edit-14m.gguf")));
        assert!(!is_model(Path::new("/m/Qwen3.5-2B-Q4_K_M.gguf")));
    }

    #[test]
    fn labels_delete_recase_and_repunctuate_words() {
        let words = ["um,", "so", "we", "meet", "Friday."];
        let labels = [DELETE, keep(1, 0), KEEP, keep(0, 2), keep(2, 4)];
        assert_eq!(apply(&words, &labels), "So we meet, friday?");
        assert_eq!(apply(&["yes."], &[keep(0, 1)]), "yes");
        assert_eq!(apply(&["."], &[KEEP]), "");
    }

    #[test]
    fn names_and_the_word_i_keep_their_spelling() {
        for word in ["I", "I'm", "I’ll", "iPhone", "McDonald", "NASA"] {
            assert_eq!(recase(word, 1), word);
            assert_eq!(recase(word, 2), word);
        }
    }

    #[test]
    fn a_deletion_that_would_drop_the_corrected_value_is_undone() {
        let run = |text: &str, deleted: std::ops::Range<usize>| {
            let words: Vec<&str> = text.split(' ').collect();
            let mut labels = vec![KEEP; words.len()];
            labels[deleted].fill(DELETE);
            keep_lost_corrections(&words, &mut labels);
            apply(&words, &labels)
        };
        let lost = "by Friday, no wait, Thursday?";
        assert_eq!(run(lost, 2..5), lost);
        // A good correction and a lone cue are still deleted.
        assert_eq!(run("on Tuesday no wait Wednesday", 1..4), "on Wednesday");
        assert_eq!(run("go uh no wait home", 1..4), "go home");
        assert_eq!(run("I mean we go", 0..2), "we go");
        assert_eq!(
            run("we should uh probably ask", 0..3),
            "we should probably ask"
        );
        assert_eq!(run("do not send", 1..2), "do not send");
        assert_eq!(run("ask the the team", 1..2), "ask the team");
        assert_eq!(run("you can go", 0..1), "you can go");
        assert_eq!(run("I know", 1..2), "I know");
        assert_eq!(run("by Friday no wait", 1..4), "by Friday no wait");
    }

    #[test]
    fn an_unsure_delete_keeps_the_word() {
        let mut scores = [0.0; LABELS];
        scores[keep(1, 3)] = 1.0;
        scores[DELETE] = 2.0;
        assert_eq!(choose(&scores), keep(1, 3));
        scores[DELETE] = 9.0;
        assert_eq!(choose(&scores), DELETE);
    }

    #[test]
    fn a_long_text_splits_between_sentences_and_keeps_a_correction_together() {
        let sentence = |first: &str| {
            let mut words = vec![first.to_owned()];
            words.extend(std::iter::repeat_n("word".to_owned(), 48));
            words.push("end.".to_owned());
            words
        };
        let text = [sentence("one"), sentence("two"), sentence("Actually,")].concat();
        let words: Vec<&str> = text.iter().map(String::as_str).collect();
        // "Actually" joins the sentence before it, which then does not fit the first chunk.
        assert_eq!(chunk_lengths(&words), [50, 100]);
        assert_eq!(chunk_lengths(&["a"; 115]), [115]);
        assert_eq!(chunk_lengths(&["a"; 300]), [110, 110, 80]);
        assert!(!starts_a_repair(&["nobody", "came"]));
    }

    #[test]
    fn a_large_deletion_or_another_script_is_not_accepted() {
        let text = "word ".repeat(20);
        assert!(!keeps_enough("word", &text));
        assert!(keeps_enough("a", "um a"));
        assert!(mostly_not_latin("यह एक वाक्य है"));
        assert!(!mostly_not_latin("meet at the café"));
    }
}
