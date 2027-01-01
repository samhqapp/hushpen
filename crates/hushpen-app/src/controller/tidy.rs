//! The clean-up-selection shortcut: the text selected in the focused app gets the same cleanup
//! as a dictation (the rules, then the AI cleanup when it is on, on the cleanup route), and a
//! paste puts the result in the selection's place, so one undo in that app brings the original
//! back. Like Command Mode, the selection stays in memory and is never logged.

use super::command::SELECTION_WAIT;
use super::{Controller, InsertSupport, pipeline};
use crate::ai_cleanup;
use crate::controller::CancelToken;
use crate::hook;
use gpui_kit::Context;
use hushpen_core::dictation::{Cue, State};
use hushpen_core::dictionary;
use hushpen_core::error::{CLEAN_NO_SELECTION, LLM_UNAVAILABLE};
use hushpen_core::llm_prompt::Tuned;
use hushpen_platform::insert::Target;
use std::sync::Arc;

/// One step of a running clean-up, for the run that the number names.
pub(super) type TidyAnswer = (u64, TidyStep);

pub(super) enum TidyStep {
    /// The selection read, or `None` once [`SELECTION_WAIT`] passed.
    Selected(Option<String>),
    /// The cleaned text, or the code of the failure.
    Cleaned(Result<String, String>),
}

/// The clean-up that runs now.
pub(super) struct Tidying {
    seq: u64,
    /// The app that had the selection; the paste goes there or nowhere.
    target: Target,
    /// The selection, once read.
    original: Option<String>,
    /// Ends the AI step early.
    token: Arc<CancelToken>,
}

const UNCHANGED: &str = "CLEAN_UNCHANGED";
const FOCUS_MOVED: &str = "CLEAN_FOCUS_MOVED";

impl Controller {
    /// Whether a clean-up is between its selection read and its paste, for the flow bar.
    pub fn tidying(&self) -> bool {
        self.tidying
            .as_ref()
            .is_some_and(|tidying| tidying.original.is_some())
    }

    /// The cross of the flow bar while the AI model gets ready: the selection stays as it is, and
    /// an answer that still comes has no run to go to.
    pub fn stop_tidying(&mut self, cx: &mut Context<Self>) {
        if let Some(tidying) = self.tidying.take() {
            tidying.token.cancel();
            hook::record_event("clean", "stopped");
            self.tidy_cue(Cue::Cancel);
            cx.notify();
        }
    }

    /// Reads the selection on a worker thread; [`Self::tidy_answer`] takes it from there.
    pub(super) fn clean_selection_pressed(&mut self, cx: &mut Context<Self>) {
        // The selection read presses the copy keys, which must not land in a running session.
        let resting = matches!(
            self.machine.state(),
            State::Idle | State::Done | State::Cancelled | State::Failed
        );
        if !resting || self.selecting.is_some() || self.speaking.is_some() || self.tidying.is_some()
        {
            hook::record_event("clean", "shortcut busy");
            return;
        }
        let InsertSupport::Ready(inserter) = &self.insert else {
            self.tidy_refused(CLEAN_NO_SELECTION, "Select text first");
            return;
        };
        let inserter = Arc::clone(inserter);
        let target = inserter.target();
        self.selection_seq += 1;
        let seq = self.selection_seq;
        let answers = self.tidied.clone();
        let read_target = target.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let text = inserter.selection(&read_target);
            let _ = answers.unbounded_send((seq, TidyStep::Selected(text)));
        }));
        if let Err(error) = spawned {
            log::warn!("{CLEAN_NO_SELECTION} could not start the selection read: {error}");
            self.tidy_refused(CLEAN_NO_SELECTION, "Select text first");
            return;
        }
        let deadline = self.tidied.clone();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(SELECTION_WAIT).await;
            let _ = deadline.unbounded_send((seq, TidyStep::Selected(None)));
        })
        .detach();
        self.tidying = Some(Tidying {
            seq,
            target,
            original: None,
            token: Arc::default(),
        });
    }

    pub(super) fn tidy_answer(&mut self, (seq, step): TidyAnswer, cx: &mut Context<Self>) {
        let Some(tidying) = self.tidying.as_mut().filter(|tidying| tidying.seq == seq) else {
            return;
        };
        match step {
            // A late deadline after the read already answered changes nothing.
            TidyStep::Selected(_) if tidying.original.is_some() => return,
            TidyStep::Selected(text) => match text.filter(|text| !text.trim().is_empty()) {
                Some(text) => {
                    tidying.original = Some(text.clone());
                    let token = Arc::clone(&tidying.token);
                    self.tidy_cue(Cue::Start);
                    self.tidy(seq, text, token);
                }
                None => {
                    self.tidying = None;
                    self.tidy_refused(CLEAN_NO_SELECTION, "Select text first");
                }
            },
            TidyStep::Cleaned(result) => {
                let tidying = self.tidying.take();
                let original = tidying.as_ref().and_then(|t| t.original.as_deref());
                match result {
                    Ok(text) if Some(text.as_str()) == original => {
                        self.tidy_refused(UNCHANGED, "Already clean");
                    }
                    Ok(text) => self.tidy_paste(tidying, text, cx),
                    Err(code) => {
                        let code = super::command::edit_failure_code(&code);
                        self.tidy_cue(Cue::Cancel);
                        self.tidy_refused(code, "Cleanup failed. Text unchanged");
                    }
                }
            }
        }
        cx.notify();
    }

    /// The rules run here; the AI step, when it is on, runs on a worker thread with the same
    /// limits as a dictation's.
    fn tidy(&mut self, seq: u64, text: String, token: Arc<CancelToken>) {
        let rule = self.rule_cleanup(&text);
        if !self.ai_wanted() || rule.trim().is_empty() {
            let _ = self
                .tidied
                .unbounded_send((seq, TidyStep::Cleaned(Ok(rule))));
            return;
        }
        // A selection is written text: it gets a proofread, never the dictation profile's style.
        let language = pipeline::text_language(None, &self.language(), "");
        let cleaner = self.cleanup_cleaner(None).map(|mut cleaner| {
            // Nothing detects the language of written text: the dictation setting says it.
            cleaner.set_language(if language.is_empty() { "en" } else { &language });
            cleaner.set_profile(Tuned::selection());
            cleaner
        });
        let timeout = if self.ai_uses_endpoint() {
            self.ai_timeout()
        } else {
            pipeline::model_timeout(self.ai_timeout(), &rule)
        };
        let keep = dictionary::phrases_in(&rule, &self.dictionary());
        let progress = Arc::clone(&self.ai_progress);
        let answers = self.tidied.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let record =
                ai_cleanup::run(cleaner.as_deref(), &rule, &keep, timeout, &token, &progress);
            let result = match record {
                Some(record) => {
                    hook::record_event(
                        "clean",
                        &format!(
                            "ai {} {} {}ms",
                            record.outcome.key(),
                            record.code,
                            record.ms
                        ),
                    );
                    record.text.ok_or(record.code)
                }
                None => Err(LLM_UNAVAILABLE.to_owned()),
            };
            let _ = answers.unbounded_send((seq, TidyStep::Cleaned(result)));
        }));
        if let Err(error) = spawned {
            log::warn!("{LLM_UNAVAILABLE} could not start the selection cleanup: {error}");
            let _ = self
                .tidied
                .unbounded_send((seq, TidyStep::Cleaned(Err(LLM_UNAVAILABLE.to_owned()))));
        }
    }

    /// Pastes over the selection, unless the focus moved to another window meanwhile.
    fn tidy_paste(&mut self, tidying: Option<Tidying>, text: String, cx: &mut Context<Self>) {
        let InsertSupport::Ready(inserter) = &self.insert else {
            return;
        };
        let moved = tidying.is_none_or(|tidying| inserter.target().window != tidying.target.window);
        if moved {
            self.tidy_cue(Cue::Cancel);
            self.tidy_refused(FOCUS_MOVED, "The focus moved. Text unchanged");
            return;
        }
        hook::record_event("clean", "shortcut paste");
        self.paste_text(text, None, cx);
    }

    fn tidy_refused(&mut self, code: &'static str, message: &str) {
        hook::record_event("clean", &format!("shortcut {code}"));
        self.show_flash(code, message.to_owned());
    }

    /// Only the sound: a clean-up never mutes the system output the way a dictation does.
    fn tidy_cue(&self, cue: Cue) {
        if let (Some(volume), Some(cues)) = (self.cue_volume(), &self.cues) {
            cues(cue, volume);
        }
    }
}
