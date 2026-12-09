//! Eager cleanup (D-64): while the user talks, each finished eager part (D-60) is cleaned on its
//! own, so at Stop only the last part is left. A part that continues the sentence before it, or
//! corrects it ("no wait"), is joined to that part and the two are cleaned again together, so
//! no cut lands inside a sentence or between a word and its correction.

use super::{Cleaner, PIECE_CHARS, Progress, Record, run};
use crate::controller::CancelToken;
use hushpen_core::cleanup::outcome::Outcome;
use hushpen_core::cleanup::pieces::joins_next;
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
    /// The raw text of each group, in spoken order.
    groups: Vec<String>,
    /// A retry changed text that was already sent: the whole text is cleaned at Stop instead.
    broken: bool,
    jobs: Option<Sender<(usize, String)>>,
    worker: Option<JoinHandle<Vec<Option<Done>>>>,
}

impl Eager {
    /// Starts the worker that cleans each group as it comes, one at a time.
    pub fn start(cleaner: Box<dyn Cleaner>, rules: Rules, limit: Limit) -> std::io::Result<Self> {
        let token = Arc::new(CancelToken::default());
        let (jobs, queue) = channel::<(usize, String)>();
        let cancel = Arc::clone(&token);
        let worker = std::thread::Builder::new()
            .name("hushpen-eager-cleanup".into())
            .spawn(move || {
                let mut done: Vec<Option<Done>> = Vec::new();
                for (index, raw) in queue {
                    let (rule, keep) = rules(&raw);
                    let record = if rule.trim().is_empty() {
                        Record::off()
                    } else {
                        let Some(record) = run(
                            Some(cleaner.as_ref()),
                            &rule,
                            &keep,
                            limit(&rule),
                            &cancel,
                            &Progress::default(),
                        ) else {
                            break;
                        };
                        record
                    };
                    if done.len() <= index {
                        done.resize_with(index + 1, || None);
                    }
                    // A later job for the same group is its joined text: it replaces the first.
                    done[index] = Some((rule, record));
                }
                done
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
                Some(tail) if !state.broken && !state.groups.is_empty() => {
                    let tail = tail.trim().to_owned();
                    if !tail.is_empty() {
                        state.add(tail);
                    }
                    state.jobs = None;
                    state.worker.take().map(|worker| Waiting {
                        groups: state.groups.len(),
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
    /// Queues `part` alone, or joined to the group before it when it continues or corrects it.
    fn add(&mut self, part: String) {
        let join = self
            .groups
            .last()
            .is_some_and(|last| last.len() < PIECE_CHARS && joins_next(last, &part));
        if join && let Some(last) = self.groups.last_mut() {
            last.push(' ');
            last.push_str(&part);
        } else {
            self.groups.push(part);
        }
        let index = self.groups.len() - 1;
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send((index, self.groups[index].clone()));
        }
    }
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
    groups: usize,
    worker: JoinHandle<Vec<Option<Done>>>,
    began: Instant,
}

impl Waiting {
    /// The cleaned text of every group, joined. `None` when the worker stopped early (a cancel)
    /// so a group has no answer. The record is `Used` when the model's text was used for at
    /// least one group; a group it failed keeps its rule text. `ms` is the wait after Stop.
    pub fn wait(self) -> Option<Record> {
        let done = self.worker.join().ok()?;
        if done.len() != self.groups || done.iter().any(Option::is_none) {
            return None;
        }
        let mut text = Vec::with_capacity(self.groups);
        let mut first_failure = None;
        let mut used = false;
        for (rule, record) in done.into_iter().flatten() {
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
            Some(record) if !used => Record { ms, ..record },
            _ => Record {
                outcome: Outcome::Used,
                code: Outcome::Used.code(None),
                text: Some(text.join(" ")),
                ms,
            },
        })
    }
}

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
