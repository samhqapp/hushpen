//! Eager cleanup (D-64): while the user talks, each finished eager part (D-60) is cleaned on its
//! own, so at Stop only the last part is left. A part that continues the sentence before it, or
//! corrects it ("no wait"), is cleaned again with the last sentence the model wrote for the text
//! before it, so no cut lands inside a sentence or between a word and its correction, and a
//! dictation without spoken punctuation is still cut at the model's sentence ends.

use super::{Cleaner, PIECE_CHARS, Progress, Record, run};
use crate::controller::CancelToken;
use hushpen_core::cleanup::outcome::Outcome;
use hushpen_core::cleanup::pieces::{joins_next, last_sentence};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The rule text of a raw piece and the dictionary words it has.
pub type Rules = Arc<dyn Fn(&str) -> (String, Vec<String>) + Send + Sync>;
/// The model step's limit for a rule text.
pub type Limit = Arc<dyn Fn(&str) -> Duration + Send + Sync>;

/// One group's cleanup: its rule text and how the model step ended.
type Done = (String, Record);

pub struct Eager {
    state: Mutex<State>,
    token: Arc<CancelToken>,
}

#[derive(Default)]
struct State {
    /// The joined text of the parts so far, as the engine sent it.
    seen: String,
    /// How many parts were queued.
    parts: usize,
    /// A retry changed text that was already sent: the whole text is cleaned at Stop instead.
    broken: bool,
    jobs: Option<Sender<String>>,
    /// The cleaned groups in spoken order, or `None` when a cancel stopped the worker.
    worker: Option<JoinHandle<Option<Vec<Done>>>>,
}

impl Eager {
    /// Starts the worker that cleans each part as it comes, one at a time.
    pub fn start(cleaner: Box<dyn Cleaner>, rules: Rules, limit: Limit) -> std::io::Result<Self> {
        let token = Arc::new(CancelToken::default());
        let (jobs, queue) = channel::<String>();
        let cancel = Arc::clone(&token);
        let worker = std::thread::Builder::new()
            .name("hushpen-eager-cleanup".into())
            .spawn(move || {
                let clean = |raw: &str| -> Option<Done> {
                    let (rule, keep) = rules(raw);
                    if rule.trim().is_empty() {
                        return Some((rule, Record::off()));
                    }
                    let progress = Progress::default();
                    let record = run(
                        Some(cleaner.as_ref()),
                        &rule,
                        &keep,
                        limit(&rule),
                        &cancel,
                        &progress,
                    )?;
                    Some((rule, record))
                };
                let mut done: Vec<Done> = Vec::new();
                // The last group: its raw text and its cleanup, open to the next part.
                let mut open: Option<(String, Done)> = None;
                for part in queue {
                    let raw = match open.take() {
                        Some((raw, last)) if raw.len() < PIECE_CHARS && joins_next(&raw, &part) => {
                            let tail = keep_all_but_last_sentence(&raw, last, &mut done);
                            format!("{tail} {part}")
                        }
                        Some((_, last)) => {
                            done.push(last);
                            part
                        }
                        None => part,
                    };
                    let cleaned = clean(&raw)?;
                    open = Some((raw, cleaned));
                }
                done.extend(open.map(|(_, last)| last));
                Some(done)
            })?;
        Ok(Self {
            state: Mutex::new(State {
                jobs: Some(jobs),
                worker: Some(worker),
                ..State::default()
            }),
            token,
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Takes the joined text of the finished parts, as the live job sends it.
    pub fn feed(&self, joined: &str) {
        let mut state = self.lock();
        if state.broken || state.jobs.is_none() {
            return;
        }
        let Some(new) = joined.strip_prefix(state.seen.as_str()) else {
            state.broken = true;
            return;
        };
        let new = new.trim().to_owned();
        state.seen = joined.to_owned();
        if !new.is_empty() {
            state.add(new);
        }
    }

    /// Ends the feed with `raw`, the whole transcript: its last part is queued, and the result
    /// waits for every group. `None` when nothing was cleaned early or a retry changed a sent
    /// part; then the whole text is cleaned as before.
    pub fn finish(&self, raw: &str) -> Option<Waiting> {
        let waiting = {
            let mut state = self.lock();
            match raw.strip_prefix(state.seen.as_str()) {
                Some(tail) if !state.broken && state.parts > 0 => {
                    let tail = tail.trim().to_owned();
                    if !tail.is_empty() {
                        state.add(tail);
                    }
                    state.jobs = None;
                    state.worker.take().map(|worker| Waiting {
                        worker,
                        began: Instant::now(),
                    })
                }
                _ => None,
            }
        };
        if waiting.is_none() {
            self.cancel();
        }
        waiting
    }

    /// Stops the worker after its current job; nothing it cleans is used.
    pub fn cancel(&self) {
        let mut state = self.lock();
        state.jobs = None;
        state.worker = None;
        self.token.cancel();
    }
}

impl State {
    fn add(&mut self, part: String) {
        self.parts += 1;
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(part);
        }
    }
}

/// Keeps every sentence the model wrote for `raw` but the last in `done`, and gives back the raw
/// words of that last sentence, to be cleaned again with the part that continues or corrects it.
/// All of `raw` when the model wrote one sentence, failed, or its words are not found.
fn keep_all_but_last_sentence(raw: &str, (rule, record): Done, done: &mut Vec<Done>) -> String {
    let Some(cleaned) = record.text.as_deref() else {
        return raw.to_owned();
    };
    let Some((start, at)) = last_sentence(raw, cleaned) else {
        return raw.to_owned();
    };
    let head = cleaned[..start].trim_end().to_owned();
    done.push((
        rule,
        Record {
            text: Some(head),
            ..record
        },
    ));
    raw[at..].to_owned()
}

impl Drop for Eager {
    fn drop(&mut self) {
        // A dictation that ends without `finish` (a discard, a Command session) leaves no work.
        let unfinished = self.lock().worker.is_some();
        if unfinished {
            self.cancel();
        }
    }
}

/// The groups of a finished dictation, still being cleaned.
pub struct Waiting {
    worker: JoinHandle<Option<Vec<Done>>>,
    began: Instant,
}

impl Waiting {
    /// The cleaned text of every group, joined. `None` when the worker stopped early (a cancel)
    /// so a group has no answer. The record is `Used` when the model's text was used for at
    /// least one group; a group it failed keeps its rule text. `ms` is the wait after Stop.
    pub fn wait(self) -> Option<Record> {
        let done = self.worker.join().ok()??;
        let mut text = Vec::with_capacity(done.len());
        let mut first_failure = None;
        let mut used = false;
        let mut timing = super::Timing::default();
        for (rule, record) in done {
            timing.add(record.timing);
            match record.text {
                Some(cleaned) => {
                    used = true;
                    text.push(cleaned);
                }
                None => {
                    text.push(rule);
                    first_failure.get_or_insert(record);
                }
            }
        }
        let ms = u64::try_from(self.began.elapsed().as_millis()).unwrap_or(u64::MAX);
        Some(match first_failure {
            Some(record) if !used => Record {
                ms,
                timing,
                ..record
            },
            _ => Record {
                outcome: Outcome::Used,
                code: Outcome::Used.code(None),
                text: Some(text.join(" ")),
                timing,
                ms,
            },
        })
    }
}

#[cfg(test)]
mod bench;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_cleanup::Attempt;

    /// Writes each text back with "[x]" around it, and keeps what it was asked.
    struct Marker(Arc<Mutex<Vec<String>>>);

    impl Cleaner for Marker {
        fn prepare(&self, _: &CancelToken, _: &Progress) -> Result<(), String> {
            Ok(())
        }
        fn clean(&self, text: &str, _: &[String], _: Duration, _: &CancelToken) -> Attempt {
            self.0.lock().unwrap().push(text.to_owned());
            Attempt::Done(format!("[{text}]"))
        }
        fn edit(&self, _: &str, _: &str, _: Duration, _: &CancelToken) -> Attempt {
            Attempt::Cancelled
        }
    }

    fn eager() -> (Eager, Arc<Mutex<Vec<String>>>) {
        let asked = Arc::default();
        let eager = Eager::start(
            Box::new(Marker(Arc::clone(&asked))),
            Arc::new(|raw: &str| (raw.to_owned(), Vec::new())),
            Arc::new(|_: &str| Duration::from_secs(3)),
        )
        .unwrap();
        (eager, asked)
    }

    #[test]
    fn each_sentence_part_is_cleaned_alone_and_the_last_at_stop() {
        let (eager, asked) = eager();
        eager.feed("We met on Friday.");
        eager.feed("We met on Friday. The deal is done.");
        let record = eager
            .finish("We met on Friday. The deal is done. Thanks all.")
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(record.outcome, Outcome::Used);
        assert_eq!(
            record.text.as_deref(),
            Some("[We met on Friday.] [The deal is done.] [Thanks all.]")
        );
        assert_eq!(asked.lock().unwrap().len(), 3);
    }

    #[test]
    fn a_correction_or_a_cut_sentence_is_cleaned_with_the_part_before() {
        let (eager, asked) = eager();
        eager.feed("Book the room for ten.");
        eager.feed("Book the room for ten. No wait, eleven thirty.");
        eager.feed("Book the room for ten. No wait, eleven thirty. Please buy milk eggs");
        let record = eager
            .finish("Book the room for ten. No wait, eleven thirty. Please buy milk eggs bread.")
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(
            record.text.as_deref(),
            Some("[Book the room for ten. No wait, eleven thirty.] [Please buy milk eggs bread.]")
        );
        assert!(
            asked
                .lock()
                .unwrap()
                .contains(&"Book the room for ten.".to_owned()),
            "the first part was cleaned early and its answer replaced"
        );
    }

    /// Writes known texts back with sentence ends, as a model does for unpunctuated speech.
    struct Punctuator(Arc<Mutex<Vec<String>>>);

    impl Cleaner for Punctuator {
        fn prepare(&self, _: &CancelToken, _: &Progress) -> Result<(), String> {
            Ok(())
        }
        fn clean(&self, text: &str, _: &[String], _: Duration, _: &CancelToken) -> Attempt {
            self.0.lock().unwrap().push(text.to_owned());
            Attempt::Done(
                match text {
                    "book the room for ten tell priya the invoice is due friday" => {
                        "Book the room for ten. Tell Priya the invoice is due Friday."
                    }
                    "tell priya the invoice is due friday i mean monday then send the slides" => {
                        "Tell Priya the invoice is due Monday. Then send the slides."
                    }
                    "then send the slides to the team" => "Then send the slides to the team.",
                    other => other,
                }
                .to_owned(),
            )
        }
        fn edit(&self, _: &str, _: &str, _: Duration, _: &CancelToken) -> Attempt {
            Attempt::Cancelled
        }
    }

    #[test]
    fn an_unpunctuated_part_is_cut_at_the_last_sentence_the_model_wrote() {
        let asked = Arc::default();
        let eager = Eager::start(
            Box::new(Punctuator(Arc::clone(&asked))),
            Arc::new(|raw: &str| (raw.to_owned(), Vec::new())),
            Arc::new(|_: &str| Duration::from_secs(3)),
        )
        .unwrap();
        let first = "book the room for ten tell priya the invoice is due friday";
        let second = format!("{first} i mean monday then send the slides");
        eager.feed(first);
        eager.feed(&second);
        let record = eager
            .finish(&format!("{second} to the team"))
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(
            record.text.as_deref(),
            Some(
                "Book the room for ten. Tell Priya the invoice is due Monday. \
                 Then send the slides to the team."
            )
        );
        assert_eq!(
            *asked.lock().unwrap(),
            [
                first,
                "tell priya the invoice is due friday i mean monday then send the slides",
                "then send the slides to the team",
            ],
            "each job has only the last sentence before it, not the whole dictation"
        );
    }

    #[test]
    fn a_retry_that_changes_a_sent_part_cleans_the_whole_text() {
        let (eager, _) = eager();
        eager.feed("We met on Friday.");
        eager.feed("We met on Sunday. Fine.");
        assert!(eager.finish("We met on Sunday. Fine. Bye.").is_none());
    }

    #[test]
    fn a_dictation_with_one_part_is_cleaned_as_before() {
        let (eager, asked) = eager();
        assert!(eager.finish("Just this.").is_none());
        assert!(asked.lock().unwrap().is_empty());
    }
}
