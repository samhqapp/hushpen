//! The controller's part of the history: one row for each dictation outcome, the audio that
//! goes with it, and the reprocess that needs the engine. The rows themselves are read and
//! changed by the History view.

use super::facts::Ran;
use super::{Controller, failure_for};
use crate::{ai_cleanup, hook};
use futures::channel::oneshot;
use gpui_kit::Context;
use hushpen_core::cleanup::outcome::Outcome;
use hushpen_core::dictation::RowStatus;
use hushpen_core::dictionary;
use hushpen_core::error::{ENGINE_NO_SPEECH, HISTORY_WRITE_FAILED};
use hushpen_core::transcript::strip_blank_markers;
use hushpen_engine::{JobOutcome, TranscribeSpec, Transcription, dictation_language};
use hushpen_store::history::{self, Facts, Reprocessed, Row, Segment};
use hushpen_store::retention::{self, Retention};
use hushpen_store::settings::SettingsStore;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

mod archive;

/// What the steps before the save learned, kept until the row is written.
#[derive(Default)]
pub(super) struct Pending {
    pub raw: String,
    pub rule: String,
    pub duration_ms: i64,
    pub model_id: Option<String>,
    pub language_requested: Option<String>,
    /// What the user said to do with the selection, in Command Mode.
    pub instruction: Option<String>,
    /// The speech model was in memory when the recording stopped.
    pub in_memory: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReprocessState {
    Running,
    /// The row stays as it was; the text says why.
    Failed(String),
}

pub(super) fn network_ms(
    wall: Option<u64>,
    decode: Option<u64>,
    cleanup: Option<u64>,
) -> Option<i64> {
    let speech = wall
        .zip(decode)
        .map(|(wall, decode)| wall.saturating_sub(decode));
    speech
        .into_iter()
        .chain(cleanup)
        .reduce(u64::saturating_add)
        .and_then(|ms| i64::try_from(ms).ok())
}

/// Milliseconds after Stop at which each step of one dictation happened, such as
/// `flushed=41 speech=212 cleanup_start=213 cleanup_end=480 insert_start=481 field=530
/// insert_end=533`. `field_ms` is when the app took the text, counted from the insert start.
pub(super) fn stage_line(
    stop: std::time::Instant,
    found: &super::runs::Found,
    field_ms: Option<u64>,
) -> String {
    use std::fmt::Write;
    let ms = |at: std::time::Instant| at.saturating_duration_since(stop).as_millis() as u64;
    let field = found
        .insert_at
        .zip(field_ms)
        .map(|(at, field)| at + std::time::Duration::from_millis(field));
    let mut line = String::new();
    for (name, at) in [
        ("flushed", found.flushed_at),
        ("speech", found.speech_at),
        ("cleanup_start", found.cleanup_at),
        ("cleanup_end", found.ready_at),
        ("insert_start", found.insert_at),
        ("field", field),
        ("insert_end", Some(std::time::Instant::now())),
    ] {
        if let Some(at) = at {
            let _ = write!(
                line,
                "{}{name}={}",
                if line.is_empty() { "" } else { " " },
                ms(at)
            );
        }
    }
    line
}

impl Controller {
    /// The `audio/<id>.wav` path of a row, when the file is there.
    pub fn audio_file(&self, row: &Row) -> Option<PathBuf> {
        let path = self.storage.data.root().join(row.audio_path.as_deref()?);
        path.is_file().then_some(path)
    }

    pub fn history_revision(&self) -> u64 {
        self.history_revision
    }

    /// Tells the History view that a row came from somewhere other than a dictation, such as an
    /// import or a read aloud, so it reads the list again.
    pub fn history_changed(&mut self, cx: &mut Context<Self>) {
        self.history_revision += 1;
        cx.notify();
    }

    pub fn retention(&self) -> Retention {
        retention_of(&self.storage.settings)
    }

    pub fn reprocess_state(&self) -> Option<&(String, ReprocessState)> {
        self.reprocess.as_ref()
    }

    /// Saves the row of a finished, failed, or cancelled run and moves its audio to
    /// `audio/<id>.wav`. A write error is logged by its code; the text stays in memory for
    /// "Paste last transcript".
    pub(super) fn record_history(
        &mut self,
        session: u64,
        status: RowStatus,
        text: &Option<String>,
        code: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let (insert_outcome, target_app) = if self.run_of(session).note.saved.is_some() {
            ("note".to_owned(), None)
        } else {
            self.insert_summary(session, text.is_some())
        };
        let field_ms = match &*self.last_insert.lock().unwrap_or_else(|p| p.into_inner()) {
            Some((owner, _, report)) if *owner == session => report.first_receipt_ms,
            _ => None,
        };
        let retention = self.retention();
        let run = self.run_of(session);
        let wav = run.wav.clone().filter(|path| path.is_file());
        if wav.is_none() && text.is_none() {
            return;
        }
        let created_at = history::now_ms();
        let id = history::new_id(u64::try_from(created_at).unwrap_or(0));
        let speech = run.cancel.as_ref().and_then(|token| token.speech.get());
        let (detected, ai, segments, decode_ms, process_ms, stages) = {
            let mut found = super::runs::lock(&run.found);
            let stages = speech.map(|speech| stage_line(speech.started, &found, field_ms));
            if let Some(stages) = &stages {
                log::info!("DICTATION_STAGES session={session} {stages}");
            }
            (
                found.language.clone(),
                found.ai.clone(),
                std::mem::take(&mut found.segments),
                found.decode_ms,
                speech.zip(found.ready_at).map(|(speech, ready)| {
                    ready.saturating_duration_since(speech.started).as_millis() as i64
                }),
                stages,
            )
        };
        let speech_wall = speech
            .and_then(|speech| speech.remote_wall.get())
            .map(|wall| wall.as_millis() as u64);
        let clip = Duration::from_millis(u64::try_from(run.pending.duration_ms).unwrap_or(0));
        let ran = Ran {
            since: speech.and_then(|speech| speech.started.checked_sub(clip)),
            in_memory: run.pending.in_memory,
            remote_speech: speech_wall.is_some(),
            cleanup: ai.as_ref().map(|record| record.timing).unwrap_or_default(),
        };
        let facts = self.facts(&ran, cx);
        let run = self.run_of(session);
        let pending = &run.pending;
        let non_empty = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        let status_key = match status {
            RowStatus::Done => "completed",
            RowStatus::Cancelled => "cancelled",
            RowStatus::Failed => "failed",
        };
        let keep_audio = wav.is_some() && retention.keeps(status_key);
        let dropped_audio = wav.is_some() && !keep_audio;
        let raw_text = match status {
            RowStatus::Cancelled => text.clone().or_else(|| non_empty(&pending.raw)),
            _ => non_empty(&pending.raw),
        };
        let command = run.command;
        let cleanup = ai.as_ref().map(|record| record.timing).unwrap_or_default();
        let row = Row {
            id: id.clone(),
            created_at,
            kind: if command { "command" } else { "dictation" }.to_owned(),
            status: status_key.to_owned(),
            error_code: code.map(str::to_owned),
            duration_ms: pending.duration_ms,
            process_ms,
            transcribe_ms: decode_ms.and_then(|ms| i64::try_from(ms).ok()),
            cleanup_ms: cleanup.compute_ms.and_then(|ms| i64::try_from(ms).ok()),
            network_ms: network_ms(speech_wall, decode_ms, cleanup.network_ms),
            stages,
            model_id: pending.model_id.clone(),
            language_requested: pending.language_requested.clone(),
            language_detected: detected,
            prompt: run.prompt.clone(),
            // A command row keeps the instruction and the edited text only: the selection is
            // never saved, and the model's text is the final text.
            raw_text: raw_text.filter(|_| !command),
            rule_text: non_empty(&pending.rule).filter(|_| !command),
            llm_text: ai
                .as_ref()
                .and_then(|record| record.text.clone())
                .filter(|_| !command),
            instruction: pending.instruction.clone().filter(|_| command),
            llm_outcome: ai.as_ref().map(|record| record.outcome.key().to_owned()),
            final_text: match status {
                RowStatus::Cancelled => None,
                _ => text.clone(),
            },
            insert_outcome: Some(insert_outcome),
            target_app,
            audio_path: keep_audio.then(|| format!("audio/{id}.wav")),
            audio_removed_at: dropped_audio.then_some(created_at),
            source_name: None,
            facts: Some(facts),
        };
        if let Err(error) = history::save(&self.storage.database, &row, &segments) {
            log::error!("{HISTORY_WRITE_FAILED} the history row was not saved: {error}");
            hook::record_event("history", &format!("write-failed {HISTORY_WRITE_FAILED}"));
            return;
        }
        let cleaned = ai
            .as_ref()
            .is_some_and(|record| record.outcome == Outcome::Used);
        if !command && row.status == "completed" && cleaned && !self.ai_uses_endpoint() {
            self.mark_cleanup_model(created_at);
        }
        if let Some(wav) = wav {
            let kept = if keep_audio {
                Some(self.archive_audio(&wav, &id))
            } else {
                if let Err(error) = fs::remove_file(&wav) {
                    log::warn!("the audio of a finished run was not removed: {error}");
                }
                None
            };
            self.run_of(session).wav = kept;
        }
        self.history_revision += 1;
        #[cfg(target_os = "macos")]
        if keep_audio && !command && status == RowStatus::Done && row.duration_ms >= 60_000 {
            self.compact_recording(session, id.clone(), cx);
        }
        self.last_row = Some(id);
        hook::record_event("history", &format!("saved {}", row.status));
    }

    /// Marks the local cleanup model as used today, for the anonymous usage number. The row
    /// names only the speech model.
    fn mark_cleanup_model(&self, created_at: i64) {
        let Some(model) = self.cleanup_model_id() else {
            return;
        };
        if let Err(error) = history::add_day_model(&self.storage.database, created_at, &model) {
            log::warn!("the cleanup model of the day was not saved: {error}");
        }
    }

    /// The text the model produced for `session` and that went in, if its AI step ended `used`.
    pub(super) fn ai_text_of(&self, session: u64) -> Option<String> {
        let run = self.runs.get(&session)?;
        let found = super::runs::lock(&run.found);
        found
            .ai
            .as_ref()
            .filter(|record| record.outcome == hushpen_core::cleanup::outcome::Outcome::Used)
            .and_then(|record| record.text.clone())
    }

    /// What the insertion of this session did: the outcome key and the app that got the text.
    /// A run with no text inserted nothing.
    fn insert_summary(&self, session: u64, has_text: bool) -> (String, Option<String>) {
        let slot = self.last_insert.lock().unwrap_or_else(|p| p.into_inner());
        match &*slot {
            Some((owner, _, report)) if *owner == session && has_text => (
                report.outcome.key().to_owned(),
                Some(report.target.clone()).filter(|target| !target.is_empty()),
            ),
            _ => ("none".to_owned(), None),
        }
    }

    /// Moves the session audio to the audio folder. When the move fails the file stays where
    /// it was and the path that comes back is that one.
    fn archive_audio(&self, wav: &Path, id: &str) -> PathBuf {
        let folder = self.storage.data.audio_dir();
        let target = folder.join(format!("{id}.wav"));
        let moved = fs::create_dir_all(&folder)
            .and_then(|()| fs::rename(wav, &target).or_else(|_| copy_then_remove(wav, &target)));
        match moved {
            Ok(()) => target,
            Err(error) => {
                log::warn!("the audio of a history row could not be moved: {error}");
                wav.to_path_buf()
            }
        }
    }

    /// Runs the engine again on the audio of a row with the current model, language, and
    /// dictionary, then replaces the row's text. Nothing is inserted and no row is added.
    pub fn reprocess(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if matches!(self.reprocess, Some((_, ReprocessState::Running))) {
            return Err(
                "Another transcript is being transcribed again. Wait for it to finish.".into(),
            );
        }
        let row = history::get(&self.storage.database, id)
            .map_err(|error| error.to_string())?
            .ok_or("That transcript is no longer in the history.")?;
        if row.kind == "read" {
            return Err("A read aloud has no recording to transcribe.".into());
        }
        let wav = self
            .audio_file(&row)
            .ok_or("The audio of this transcript is not available.")?;
        if let Some(blocker) = self.blocker(cx) {
            return Err(blocker.message);
        }
        let model = self.models.read(cx).effective();
        let dictionary = self.dictionary();
        let prompt = dictionary::prompt_for_model(&model, &dictionary);
        let requested = self.language();
        let mut spec = TranscribeSpec {
            wav_path: wav,
            language: dictation_language(&model, &requested),
            prompt: prompt.clone(),
        };
        let token = Arc::new(super::CancelToken::default());
        let run = self.runner();
        let rules = self.rules();
        let enabled = self.ai_wanted() && row.kind == "dictation";
        let mut cleaner = if enabled {
            self.cleanup_cleaner(Some(row.target_app.as_deref().unwrap_or_default()))
        } else {
            None
        };
        let endpoint = self.ai_uses_endpoint();
        let timeout = self.ai_timeout();
        let in_memory = self.holds_speech_model();
        let microphone = row.facts.as_ref().and_then(|facts| facts.microphone);
        let started = std::time::Instant::now();
        let _ = token.speech.set(super::runs::Speech::new(started, enabled));
        let retry = move || {
            let _decoded = archive::prepare(&mut spec.wav_path)
                .map_err(|_| "Could not decode the saved recording.")?;
            let done = match run(spec, Arc::clone(&token)) {
                JobOutcome::Done(done) => done,
                JobOutcome::Failed(error) => return Err(failure_for(&error.code).1),
                JobOutcome::Cancelled => return Err("Transcribing again was canceled."),
            };
            let raw = strip_blank_markers(&done.text);
            let rule = rules(&raw).trim().to_owned();
            if rule.is_empty() {
                return Err(failure_for(ENGINE_NO_SPEECH).1);
            }
            if let Some(cleaner) = &mut cleaner {
                let heard = Some(done.language.clone());
                let language = super::pipeline::text_language(heard, &requested, &model, &raw);
                cleaner.set_language(&language);
            }
            let ai = if enabled {
                let limit = if endpoint {
                    timeout
                } else {
                    super::pipeline::model_timeout(timeout, &rule)
                };
                ai_cleanup::run(
                    cleaner.as_deref(),
                    &rule,
                    &dictionary::phrases_in(&rule, &dictionary),
                    limit,
                    &token,
                    &ai_cleanup::Progress::default(),
                )
                .ok_or("Transcribing again was canceled.")?
            } else {
                ai_cleanup::Record::off()
            };
            let wall = token
                .speech
                .get()
                .and_then(|s| s.remote_wall.get())
                .map(|w| w.as_millis() as u64);
            let ran = Ran {
                since: Some(started),
                in_memory,
                remote_speech: wall.is_some(),
                cleanup: ai.timing,
            };
            let result = Reprocessed {
                process_ms: Some(started.elapsed().as_millis().max(1) as i64),
                transcribe_ms: i64::try_from(done.decode_ms).ok(),
                network_ms: network_ms(wall, Some(done.decode_ms), ai.timing.network_ms),
                cleanup_ms: ai.timing.compute_ms.and_then(|ms| i64::try_from(ms).ok()),
                segments: segments_of(&done),
                model_id: Some(model),
                language_requested: Some(requested),
                language_detected: Some(done.language).filter(|code| code != "und"),
                prompt,
                raw_text: raw,
                final_text: ai.text.clone().unwrap_or_else(|| rule.clone()),
                rule_text: rule,
                llm_text: ai.text,
                llm_outcome: enabled.then(|| ai.outcome.key().to_owned()),
                facts: None,
            };
            Ok((result, ran))
        };
        let (reply, answer) = oneshot::channel();
        let spawned = (self.spawn)(Box::new(move || {
            let _ = reply.send(retry());
        }));
        if let Err(error) = spawned {
            log::warn!("could not start the reprocess: {error}");
            return Err("Transcribing again could not start. Try again.".into());
        }
        let id = id.to_owned();
        self.reprocess = Some((id.clone(), ReprocessState::Running));
        hook::record_event("history", &format!("reprocess started {id}"));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = answer
                .await
                .unwrap_or(Err("Transcribing again was canceled."));
            let _ = this.update(cx, |me, cx| {
                let outcome = outcome.map(|(result, ran): (Reprocessed, Ran)| Reprocessed {
                    // The audio is the old one, so it still comes from the old microphone.
                    facts: Some(Facts {
                        microphone,
                        ..me.facts(&ran, cx)
                    }),
                    ..result
                });
                me.reprocessed(&id, outcome, cx);
            });
        })
        .detach();
        Ok(())
    }

    fn reprocessed(
        &mut self,
        id: &str,
        outcome: Result<Reprocessed, &'static str>,
        cx: &mut Context<Self>,
    ) {
        let failure = |message: &str| ReprocessState::Failed(message.to_owned());
        let state = match outcome {
            Ok(result) => match history::reprocess(&self.storage.database, id, &result) {
                Ok(()) => {
                    self.drop_finished_audio(id);
                    // The new text is a new chance: hidden suggestions of the row show again.
                    if let Err(error) =
                        hushpen_store::suggestion::reopen(&self.storage.database, id)
                    {
                        log::warn!("the suggestions of a reprocessed row stay hidden: {error}");
                    }
                    self.history_revision += 1;
                    hook::record_event("history", &format!("reprocessed {id}"));
                    self.reprocess = None;
                    cx.notify();
                    return;
                }
                Err(error) => {
                    log::error!(
                        "{HISTORY_WRITE_FAILED} the reprocessed row was not saved: {error}"
                    );
                    failure("The new text could not be saved.")
                }
            },
            Err(message) => failure(message),
        };
        hook::record_event("history", &format!("reprocess failed {id}"));
        self.reprocess = Some((id.to_owned(), state));
        cx.notify();
    }

    /// With "never keep audio", a row that a reprocess has just finished no longer needs its
    /// audio.
    fn drop_finished_audio(&self, id: &str) {
        if self.retention() != Retention::Never {
            return;
        }
        let path = history::get(&self.storage.database, id)
            .ok()
            .flatten()
            .and_then(|row| row.audio_path);
        if let Some(path) = path
            && let Err(error) = retention::remove_audio(
                &self.storage.database,
                self.storage.data.root(),
                id,
                &path,
                history::now_ms(),
            )
        {
            log::warn!("the audio of a reprocessed row was not removed: {error}");
        }
    }
}

/// The audio retention setting, read each time so a change applies to the next run.
pub(crate) fn retention_of(settings: &SettingsStore) -> Retention {
    settings
        .get(retention::SETTING)
        .and_then(|value| value.as_str().map(Retention::from_setting))
        .unwrap_or(Retention::Days(retention::DEFAULT_DAYS))
}

/// The timed pieces of a transcription, in the shape of the `segment` table.
pub(crate) fn segments_of(done: &Transcription) -> Vec<Segment> {
    done.segments
        .iter()
        .enumerate()
        .map(|(idx, segment)| Segment {
            idx: idx as i64,
            start_ms: i64::try_from(segment.start_ms).unwrap_or(0),
            end_ms: i64::try_from(segment.end_ms).unwrap_or(0),
            text: segment.text.clone(),
        })
        .collect()
}

fn copy_then_remove(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::copy(from, to)?;
    fs::remove_file(from)
}
