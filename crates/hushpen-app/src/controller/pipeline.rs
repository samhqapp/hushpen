//! The steps of one dictation: the checks before a start, the capture, the transcription,
//! the cleanup, and the history row. The run loop lives here too: the tick, the hook report of
//! a state change, and the microphone and engine watchers.

use super::runs::{Found, lock};
use super::{
    CUE_SOUNDS_SETTING, CUE_VOLUME_SETTING, CancelToken, Controller, LastAi, Notice, Phase, arm,
    command, config_from, failure_for, history,
};
use crate::ai_cleanup;
use crate::hook;
use crate::mic::{self, CaptureState};
use gpui_kit::Context;
use hushpen_core::catalog::{LLM_EDIT, LLM_GENERAL, Languages, SPEECH_UNIFIED, llm_file};
use hushpen_core::dictation::{AppEvent, Cue, Mode, RowStatus, State};
use hushpen_core::error::{CAPTURE_FAILED, ENGINE_CRASHED, ENGINE_NO_SPEECH, LLM_UNAVAILABLE};
use hushpen_core::language::reads_as_english;
use hushpen_core::llm_prompt::{Profile, PromptFamily};
use hushpen_core::onboarding::KeyGate;
use hushpen_core::remote::{ModelKind, THIS_COMPUTER};
use hushpen_core::{cleanup, dictionary};
use hushpen_engine::{JobOutcome, TranscribeSpec, dictation_language, live_language};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CLEANUP_RULES_SETTING: &str = "cleanup.rules";

const SPOKEN_PUNCTUATION_SETTING: &str = "cleanup.spokenPunctuation";

const AI_ENABLED_SETTING: &str = "cleanup.llm.enabled";

/// Clean each eager part while the user talks (D-64).
const AI_EAGER_SETTING: &str = "cleanup.llm.eager";

const AI_MODEL_SETTING: &str = "cleanup.llm.modelId";

const AI_TIMEOUT_SETTING: &str = "cleanup.llm.timeoutMs";

const AI_ENDPOINT_TIMEOUT_SETTING: &str = "cleanup.llm.endpointTimeoutMs";

/// Extra time per dictated word for a local or server model. The model writes about as many
/// words as it reads, and a CPU server writes about 30 words a second: a 100-word paragraph took
/// up to 5 s on a CPU server and always hit the flat 3 s limit.
const AI_TIME_PER_WORD: Duration = Duration::from_millis(40);

/// The model step's limit: the setting covers a short dictation, and longer text gets more.
pub(super) fn model_timeout(base: Duration, text: &str) -> Duration {
    if base.is_zero() {
        return Duration::ZERO;
    }
    let words = u32::try_from(text.split_whitespace().count()).unwrap_or(u32::MAX);
    base.saturating_add(AI_TIME_PER_WORD.saturating_mul(words))
}

/// The language of a dictated text, or an empty string when nothing says which: the one the
/// engine heard, else the fixed `setting`, else English for an English speech model or for a
/// `text` that reads as English.
pub(super) fn text_language(
    heard: Option<String>,
    setting: &str,
    speech_model: &str,
    text: &str,
) -> String {
    heard
        .into_iter()
        .chain([setting.to_owned()])
        .find(|code| {
            !matches!(code.as_str(), "" | "auto" | "und")
                && hushpen_core::language::auto_preferences(code).is_none()
        })
        .or_else(|| {
            let entry = hushpen_core::catalog::embedded().whisper(speech_model);
            (entry.is_some_and(|entry| entry.languages == Languages::English)
                || reads_as_english(text))
            .then(|| "en".to_owned())
        })
        .unwrap_or_default()
}

impl Controller {
    /// Whether the settings ask for AI cleanup. The cleaner source picks the provider.
    pub(super) fn ai_wanted(&self) -> bool {
        if self.agent_listening() {
            return false;
        }
        self.storage
            .settings
            .get(AI_ENABLED_SETTING)
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    }

    /// Whether the AI source can edit by an instruction: the endpoint, or a local model that is
    /// not cleanup-only.
    pub(super) fn ai_edits(&self) -> bool {
        if self.ai_uses_endpoint() {
            return true;
        }
        let stored = self
            .storage
            .settings
            .get(AI_MODEL_SETTING)
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        let Some(entry) = hushpen_core::catalog::embedded().chosen_llm(&stored) else {
            return true;
        };
        if entry.id == LLM_EDIT {
            // Instructions go to the generative model, here or on the device that comes first.
            let general = self
                .storage
                .data
                .llm_models_dir()
                .join(llm_file(LLM_GENERAL));
            return hushpen_store::model_files::is_verified(&general)
                || crate::llm_host::local_is_fallback(&self.storage.settings.values());
        }
        PromptFamily::from_model_name(&llm_file(&entry.id))
            .is_none_or(PromptFamily::follows_instructions)
    }

    pub(super) fn ai_uses_endpoint(&self) -> bool {
        ai_cleanup::uses_endpoint(&self.storage)
    }

    pub(super) fn cleanup_cleaner(
        &self,
        app: Option<&str>,
    ) -> Option<Box<dyn ai_cleanup::Cleaner>> {
        let source = self.ai.as_ref()?;
        let mut cleaner = source()?;
        if ai_cleanup::selected_profile(&self.storage) == Profile::Auto {
            let profile = match (app, &self.insert) {
                (Some(label), _) => Profile::Auto.resolve(label),
                (None, super::InsertSupport::Ready(inserter)) => {
                    Profile::Auto.resolve(&inserter.target().label)
                }
                _ => Profile::General,
            };
            cleaner.set_profile(ai_cleanup::profile_of(&self.storage, profile));
        }
        Some(cleaner)
    }

    /// How long the model step may take: the endpoint has its own limit, because a network
    /// round trip is not a local generation.
    pub(super) fn ai_timeout(&self) -> Duration {
        // A server or online cleanup that comes first waits as long as the endpoint does.
        let key = if self.ai_uses_endpoint()
            || crate::llm_host::local_is_fallback(&self.storage.settings.values())
        {
            AI_ENDPOINT_TIMEOUT_SETTING
        } else {
            AI_TIMEOUT_SETTING
        };
        self.storage.settings.millis(key)
    }

    /// The rule text, then the model's rewrite when AI cleanup is on. Every way the model step
    /// can fail leaves the rule text as the answer; the pipeline hears `Cleaned` either way.
    pub(super) fn clean(&mut self, session: u64, raw: String, queue: &mut VecDeque<AppEvent>) {
        // An answer is data, never a snippet, note command or remote cleanup job.
        if self.agent_session == Some(session) {
            queue.push_back(AppEvent::Cleaned { session, text: raw });
            return;
        }
        let snippet = dictionary::is_snippet_command(&raw)
            .then(|| dictionary::snippet(&raw, &self.dictionary()))
            .flatten();
        let verbatim = snippet.is_some();
        let rule = snippet.unwrap_or_else(|| self.rule_cleanup(&raw));
        let noted = self.takes_note(session, &raw);
        let (found, eager) = {
            let run = self.run_of(session);
            if let Some(draft) = &mut run.draft {
                draft.finish_raw(&raw);
            }
            let eager = run
                .eager
                .take()
                .and_then(|eager| Some((eager.finish(&raw)?, eager)));
            run.pending.raw = raw;
            run.pending.rule = rule.clone();
            lock(&run.found).cleanup_at = Some(std::time::Instant::now());
            (Arc::clone(&run.found), eager)
        };
        let store = |last: &LastAi, record: ai_cleanup::Record| {
            lock(&found).cleaned(&record);
            *last.lock().unwrap_or_else(|p| p.into_inner()) = Some((session, record));
        };
        if verbatim || noted || !self.ai_wanted() || rule.trim().is_empty() {
            if let Some((_, eager)) = &eager {
                eager.cancel();
            }
            store(&self.last_ai, ai_cleanup::Record::off());
            queue.push_back(AppEvent::Cleaned {
                session,
                text: rule,
            });
            return;
        }
        let app = self.runs.get(&session).and_then(|run| run.draft.as_ref());
        let mut cleaner = self.cleanup_cleaner(app.map(|draft| draft.target.label.as_str()));
        if let Some(cleaner) = &mut cleaner {
            let heard = lock(&found).language.clone();
            let pending = self.runs.get(&session).map(|run| &run.pending);
            let model = pending.and_then(|pending| pending.model_id.as_deref());
            // The words as they came: the rules drop "er" and "um", which are words elsewhere.
            let raw = pending.map_or("", |pending| pending.raw.as_str());
            let model = model.unwrap_or_default();
            cleaner.set_language(&text_language(heard, &self.language(), model, raw));
        }
        let timeout = if self.ai_uses_endpoint() {
            self.ai_timeout()
        } else {
            model_timeout(self.ai_timeout(), &rule)
        };
        let token = Arc::new(CancelToken::default());
        self.run_of(session).ai_cancel = Some(Arc::clone(&token));
        let progress = self.start_cleanup_progress(session);
        let last = Arc::clone(&self.last_ai);
        let mine = Arc::clone(&found);
        let events = self.events.clone();
        let for_thread = rule.clone();
        let keep = dictionary::phrases_in(&rule, &self.dictionary());
        let spawned = (self.spawn)(Box::new(move || {
            let rule = for_thread;
            // The parts cleaned while the user talked, with the last one; else the whole text.
            let early = eager.and_then(|(waiting, eager)| {
                token.on_cancel(move || eager.cancel());
                progress.set(Some(ai_cleanup::Phase::Cleaning));
                let record = waiting.wait();
                progress.set(None);
                record
            });
            let Some(record) = early.or_else(|| {
                ai_cleanup::run(cleaner.as_deref(), &rule, &keep, timeout, &token, &progress)
            }) else {
                return;
            };
            let text = record.text.clone().unwrap_or_else(|| rule.clone());
            lock(&mine).cleaned(&record);
            if let Some(notice) = cleaner.as_ref().and_then(|cleaner| cleaner.notice()) {
                lock(&mine).remote_notice = Some(notice);
            }
            log::info!(
                "AI_CLEANUP session={session} outcome={} code={} ms={}",
                record.outcome.key(),
                record.code,
                record.ms
            );
            hook::record_event(
                "cleanup",
                &format!(
                    "ai {} {} {}ms",
                    record.outcome.key(),
                    record.code,
                    record.ms
                ),
            );
            {
                // A step that finished after its session ended must not hide a newer one.
                let mut slot = last.lock().unwrap_or_else(|p| p.into_inner());
                if slot.as_ref().is_none_or(|(owner, _)| *owner <= session) {
                    *slot = Some((session, record));
                }
            }
            let _ = events.unbounded_send((AppEvent::Cleaned { session, text }, None));
        }));
        if let Err(error) = spawned {
            log::warn!("{LLM_UNAVAILABLE} could not start the AI cleanup: {error}");
            self.run_of(session).ai_cancel = None;
            store(
                &self.last_ai,
                ai_cleanup::Record {
                    outcome: hushpen_core::cleanup::outcome::Outcome::Unavailable,
                    code: LLM_UNAVAILABLE.to_owned(),
                    text: None,
                    ms: 0,
                    timing: Default::default(),
                },
            );
            queue.push_back(AppEvent::Cleaned {
                session,
                text: rule,
            });
        }
    }

    /// What the AI step is doing now, for Home and the hook. A dictation that runs while the
    /// local model loads reads `Preparing` too, although its AI step does not wait for the load.
    pub fn ai_phase(&self) -> Option<ai_cleanup::Phase> {
        self.ai_progress.get().or_else(|| {
            let busy = matches!(self.machine.state(), State::Transcribing | State::Cleaning);
            let loading = self.ai_loading.as_ref().is_some_and(|loading| loading());
            (busy && loading && self.ai_wanted() && !self.ai_uses_endpoint())
                .then_some(ai_cleanup::Phase::Preparing)
        })
    }

    #[cfg(test)]
    pub(crate) fn show_ai_phase(&self, phase: Option<ai_cleanup::Phase>) {
        self.ai_progress.set(phase);
    }

    /// `hookctl state` `pipeline.ai`: the running phase and the newest step's outcome.
    pub(super) fn ai_json(&self) -> Value {
        let last = self.last_ai.lock().unwrap_or_else(|p| p.into_inner());
        json!({
            "phase": self.ai_phase().map(ai_cleanup::Phase::key),
            "last": last.as_ref().map(|(session, record)| json!({
                "session": session,
                "outcome": record.outcome.key(),
                "code": record.code,
                "ms": record.ms,
            })),
        })
    }

    /// The rule cleanup, unless `cleanup.rules` is off, and then the dictionary replacements,
    /// which run either way. The settings and the dictionary are read each time, so a change
    /// takes effect on the next dictation.
    pub(crate) fn rule_cleanup(&self, raw: &str) -> String {
        self.rules()(raw)
    }

    /// [`Self::rule_cleanup`] with the settings and dictionary of now, for another thread.
    pub(super) fn rules(&self) -> impl Fn(&str) -> String + Send + Sync + 'static {
        let flag = |key: &str| {
            self.storage
                .settings
                .get(key)
                .and_then(|value| value.as_bool())
                .unwrap_or(true)
        };
        let rules = flag(CLEANUP_RULES_SETTING);
        let options = cleanup::Options {
            spoken_punctuation: flag(SPOKEN_PUNCTUATION_SETTING),
        };
        let entries = self.dictionary();
        move |raw| {
            let cleaned = if rules {
                cleanup::clean(raw, &options)
            } else {
                raw.to_owned()
            };
            dictionary::apply(&cleaned, &entries)
        }
    }

    /// The eager cleanup of a dictation that starts now, when AI cleanup and
    /// `cleanup.llm.eager` are on and a cleaner is ready (D-64).
    fn start_eager(&self) -> Option<Arc<ai_cleanup::eager::Eager>> {
        let on = self
            .storage
            .settings
            .get(AI_EAGER_SETTING)
            .and_then(|value| value.as_bool())
            .unwrap_or(true);
        if !on || !self.ai_wanted() {
            return None;
        }
        // Kirinki Edit waits for the whole text: only then is its language known.
        let cleaner = self
            .cleanup_cleaner(None)
            .filter(|cleaner| cleaner.eager())?;
        let rules = self.rules();
        let entries = self.dictionary();
        let (base, endpoint) = (self.ai_timeout(), self.ai_uses_endpoint());
        ai_cleanup::eager::Eager::start(
            cleaner,
            Arc::new(move |raw: &str| {
                let rule = rules(raw);
                let keep = dictionary::phrases_in(&rule, &entries);
                (rule, keep)
            }),
            Arc::new(move |rule: &str| {
                if endpoint {
                    base
                } else {
                    model_timeout(base, rule)
                }
            }),
        )
        .map_err(|error| log::warn!("{LLM_UNAVAILABLE} could not start eager cleanup: {error}"))
        .ok()
        .map(Arc::new)
    }

    /// The personal dictionary with the words of the packs that are on.
    pub(super) fn dictionary(&self) -> Vec<dictionary::Entry> {
        crate::dictionary::dictation_entries(&self.storage)
    }

    /// Plays the cue unless the user turned the sounds off. The settings are read each time, so
    /// a change takes effect on the next cue.
    pub(super) fn play_cue(&self, cue: Cue) {
        let volume = self.cue_volume();
        if let Some(audio) = &self.dictation_audio {
            let mute = self
                .storage
                .settings
                .get("audio.muteWhileDictating")
                .and_then(|value| value.as_bool())
                .unwrap_or(true);
            audio(Some(cue), volume, mute);
        }
        if let (Some(volume), Some(cues)) = (volume, &self.cues) {
            cues(cue, volume);
        }
    }

    /// The cue volume, or `None` when the user turned the sounds off.
    pub(super) fn cue_volume(&self) -> Option<f32> {
        let settings = &self.storage.settings;
        let on = settings
            .get(CUE_SOUNDS_SETTING)
            .and_then(|value| value.as_bool())
            .unwrap_or(true);
        let volume = settings
            .get(CUE_VOLUME_SETTING)
            .and_then(|value| value.as_f64())
            .map_or(0.05, |volume| volume as f32);
        on.then_some(volume)
    }

    /// The checks before a start: a start with no usable model or engine is refused before the
    /// microphone opens. A start never waits for the session before it.
    pub(super) fn preflight(
        &mut self,
        event: &AppEvent,
        now: u64,
        adopted: &mut Option<arm::Armed>,
        cx: &mut Context<Self>,
    ) -> Result<command::Pass, String> {
        let starts = matches!(
            event,
            AppEvent::HoldDown
                | AppEvent::HandsFreeToggle
                | AppEvent::HomeToggle
                | AppEvent::FlowBarClick
        );
        let command = matches!(event, AppEvent::CommandDown);
        let repeats = matches!(
            event,
            AppEvent::PasteLast | AppEvent::ReadAloud | AppEvent::CleanSelection
        );
        let refused = match self.gate {
            KeyGate::Open => false,
            KeyGate::Closed => starts || command || repeats,
            KeyGate::Practice => command || repeats,
        };
        if refused {
            hook::record_event("onboarding", "key-blocked");
            return Err("Finish setup in the Hushpen window first.".into());
        }
        if command {
            return self.command_preflight(now, adopted, cx);
        }
        // While a session listens, these keys stop it or do nothing; they never start one.
        if !starts || self.machine.state() == State::Listening {
            return Ok(command::Pass::Go);
        }
        if let Some(blocker) = self.blocker(cx) {
            self.refused = Some(blocker.code);
            hook::record_event("dictation", &format!("blocked {}", blocker.code));
            return Err(blocker.message);
        }
        self.refused = None;
        self.selection = None;
        self.machine.set_config(config_from(&self.storage));
        Ok(command::Pass::Go)
    }

    pub(super) fn start_capture(
        &mut self,
        session: u64,
        queue: &mut VecDeque<AppEvent>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.transcript.clear();
        self.language = None;
        self.notice = None;
        self.result = None;
        self.warned = false;
        // Nemotron types its stable words, the others each finished part (D-43, D-62).
        let whole = self.models.read(cx).effective() != SPEECH_UNIFIED;
        let draft = if self.agent_start {
            self.agent_session = Some(session);
            self.agent_answer = None;
            None
        } else {
            self.begin_draft(whole)
        };
        self.runs.insert(session, super::runs::Run::default());
        self.run_of(session).note.asked = std::mem::take(&mut self.note_next);
        match self.mic.update(cx, |mic, cx| {
            mic.start(crate::mic::CaptureUse::Dictation, cx)
        }) {
            Ok(path) => {
                self.start_live(session, &path, draft, cx);
                self.run_of(session).wav = Some(path);
                Ok(())
            }
            Err(error) => {
                let message = self
                    .mic
                    .read(cx)
                    .notice()
                    .map_or_else(|| error.to_string(), |notice| notice.message.clone());
                self.run_of(session).detail = Some(message);
                self.start_failed = true;
                queue.push_back(AppEvent::CaptureError { code: error.code });
                Err(error.to_string())
            }
        }
    }

    fn start_live(
        &mut self,
        session: u64,
        wav: &Path,
        draft: Option<super::live::Draft>,
        cx: &Context<Self>,
    ) {
        // Every model starts at capture: Nemotron types as it hears, the others transcribe each
        // finished sentence while the user still talks (D-60).
        let models = self.models.read(cx);
        let model = models.effective().to_owned();
        let unified = model == SPEECH_UNIFIED;
        let local = self
            .engine
            .live_client
            .as_ref()
            .filter(|_| models.usable().is_some())
            .cloned();
        let settings = if self.agent_session == Some(session) {
            Default::default()
        } else {
            self.storage.settings.remote()
        };
        let route = settings.route(ModelKind::Speech);
        // HTTP takes a finished WAV. Starting a live job here would upload the same
        // recording again on a failed request when the batch fallback runs below.
        if route
            .ids()
            .first()
            .is_some_and(|id| settings.endpoints.iter().any(|e| e.id == *id))
        {
            return;
        }
        let events = self.events.clone();
        let language = self.language();
        let spec = TranscribeSpec {
            wav_path: wav.to_owned(),
            language: if unified {
                live_language(&language)
            } else {
                dictation_language(&model, &language)
            },
            prompt: dictionary::prompt_for_model(&model, &self.dictionary()),
        };
        // Only Nemotron's text shows while the user talks; eager parts stay hidden until stop.
        let partial: hushpen_engine::PartialSink = if unified {
            Arc::new(move |text| {
                let _ = events.unbounded_send((AppEvent::PartialText { session, text }, None));
            })
        } else {
            Arc::new(|_| {})
        };
        let (writer, partial) = super::live::Writer::for_draft(draft, partial);
        let eager = if unified || self.machine.mode() == Mode::Command {
            None
        } else {
            self.start_eager()
        };
        let partial: hushpen_engine::PartialSink = match &eager {
            Some(eager) => {
                let eager = Arc::clone(eager);
                Arc::new(move |text: String| {
                    eager.feed(&text);
                    partial(text);
                })
            }
            None => partial,
        };
        let token = Arc::new(CancelToken::default());
        let live = if route.ids().iter().any(|id| id != THIS_COMPUTER) {
            let Some(load) = crate::engine_host::wanted_load(
                &self.storage.settings.values(),
                &self.storage.data.whisper_models_dir(),
                &model,
                std::thread::available_parallelism().map_or(2, usize::from),
            ) else {
                return;
            };
            let route = crate::remote_jobs::Routing::from_storage(&self.storage);
            let found = Arc::clone(&self.run_of(session).found);
            match crate::remote_jobs::Capture::new(partial).start(
                route,
                load,
                spec,
                local,
                Arc::clone(&token),
                move |notice| lock(&found).remote_notice = Some(notice),
                &self.spawn,
            ) {
                Ok(job) => job,
                Err(error) => {
                    log::warn!("could not start paired live speech: {error}");
                    return;
                }
            }
        } else {
            let Some(client) = local.filter(|_| route.ids().iter().any(|id| id == THIS_COMPUTER))
            else {
                return;
            };
            let live = client.transcribe_live(spec, partial);
            let id = live.id();
            token.on_cancel(move || client.cancel(id));
            crate::remote_jobs::LiveJob::Local(live)
        };
        let run = self.run_of(session);
        run.writer = writer;
        run.eager = eager;
        run.cancel = Some(token);
        run.live = Some(super::runs::Live {
            job: live,
            model,
            language,
        });
    }

    /// Ends the recording of `session`. The microphone is free at once for the next start; the
    /// old WAV is finished on a worker thread, by the transcription when one follows.
    pub(super) fn stop_capture(
        &mut self,
        session: u64,
        keep: bool,
        queue: &mut VecDeque<AppEvent>,
        cx: &mut Context<Self>,
    ) {
        // Also restore on a discarded tap or a capture failure, neither needs a finish cue.
        if let Some(audio) = &self.dictation_audio {
            audio(None, None, false);
        }
        let detached = self.mic.update(cx, |mic, cx| mic.detach(keep, cx));
        let command = self.machine.session() == session && self.machine.mode() == Mode::Command;
        let selection = self.selection.take();
        let run = self.run_of(session);
        run.stop_writer();
        if !keep {
            run.cancel_live();
            run.cancel_draft();
            run.draft = None;
            run.wav = None;
            run.ended = true;
            if let Some(detached) = detached {
                let spawned = (self.spawn)(Box::new(move || {
                    let _ = detached.finish();
                }));
                if let Err(error) = spawned {
                    log::warn!("could not finish a discarded recording: {error}");
                }
            }
            return;
        }
        run.command = command;
        run.selection = selection;
        match detached {
            Some(detached) => run.stopping = Some(detached),
            None => {
                run.cancel_live();
                run.detail = Some("The recording ended before it could be transcribed.".into());
                queue.push_back(AppEvent::TranscribeFailed {
                    session,
                    code: CAPTURE_FAILED,
                });
            }
        }
    }

    /// Ends the recording of a session cancelled while it listened, and keeps its audio for
    /// Recover. A recording that cannot be finished leaves nothing to recover.
    pub(super) fn hold_capture(&mut self, session: u64, cx: &mut Context<Self>) {
        if let Some(audio) = &self.dictation_audio {
            audio(None, None, false);
        }
        let detached = self.mic.update(cx, |mic, cx| mic.detach(true, cx));
        self.selection = None;
        let run = self.run_of(session);
        run.cancel_live();
        match detached {
            Some(detached) => run.stopping = Some(detached),
            None => run.wav = None,
        }
    }

    /// The cancelled recording can no longer be recovered: its file goes, on a worker thread,
    /// because finishing it waits for the tail of the audio.
    pub(super) fn drop_audio(&mut self, session: u64) {
        let run = self.run_of(session);
        run.ended = true;
        let stopping = run.stopping.take();
        let wav = run.wav.take();
        let spawned = (self.spawn)(Box::new(move || {
            if let Some(stopping) = stopping {
                let _ = stopping.finish();
            }
            if let Some(wav) = wav {
                let _ = std::fs::remove_file(wav);
            }
        }));
        if let Err(error) = spawned {
            log::warn!("could not remove a cancelled recording: {error}");
        }
    }

    /// The session Recover would bring back now: cancelled in the last few seconds, with its
    /// audio still here.
    fn recover_session(&self) -> Option<u64> {
        let session = self.machine.recoverable((self.clock)())?;
        if self.agent_session == Some(session) {
            return None;
        }
        let run = self.runs.get(&session)?;
        (run.stopping.is_some() || run.wav.is_some()).then_some(session)
    }

    /// Whether the flow bar may offer Recover. A read: it ends nothing.
    pub fn recover_offered(&self) -> bool {
        self.recover_session().is_some()
    }

    /// The flow bar's Recover: the cancelled dictation is transcribed and goes in as if the
    /// user had finished it.
    pub fn recover(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.recover_session().is_none() {
            return Err("There is no cancelled dictation to recover.".into());
        }
        hook::record_event("dictation", "recover");
        self.dispatch(AppEvent::Recover, cx)
    }

    pub(super) fn transcribe(&mut self, session: u64, model: &str, queue: &mut VecDeque<AppEvent>) {
        let started = std::time::Instant::now();
        let cleanup = self.ai_wanted() || self.run_of(session).command;
        let (live, model, language) = match self.run_of(session).live.take() {
            Some(live) => (Some(live.job), live.model, live.language),
            None => (None, model.to_owned(), self.language()),
        };
        let model = model.as_str();
        let guessed = hushpen_engine::live_language_is_a_guess(model, &language);
        let prompt = dictionary::prompt_for_model(model, &self.dictionary());
        let in_memory = self.holds_speech_model();
        let run = self.run_of(session);
        let Some(wav) = run.wav.clone() else {
            return;
        };
        run.pending.in_memory = in_memory;
        run.pending.model_id = Some(model.to_owned());
        run.pending.language_requested = Some(language.clone());
        run.prompt = prompt.clone();
        let token = Arc::clone(run.cancel.get_or_insert_with(Default::default));
        let _ = token.speech.set(super::runs::Speech::new(started, cleanup));
        let stopping = run.stopping.take();
        let found = Arc::clone(&run.found);
        hook::record_event(
            "transcribe",
            &format!("prompt {}", prompt.as_deref().unwrap_or("")),
        );
        self.last_prompt = prompt.clone();
        let spec = TranscribeSpec {
            wav_path: wav,
            language: dictation_language(model, &language),
            prompt,
        };
        let engine = Arc::clone(&self.engine.run);
        let mut routing = crate::remote_jobs::Routing::from_storage(&self.storage);
        if self.agent_session == Some(session) {
            routing.settings = Default::default();
        }
        let values = self.storage.settings.values();
        let cpus = std::thread::available_parallelism().map_or(2, usize::from);
        let load = crate::engine_host::wanted_load(
            &values,
            &self.storage.data.whisper_models_dir(),
            model,
            cpus,
        );
        let events = self.events.clone();
        let spawned = (self.spawn)(Box::new(move || {
            if let Some(stopping) = stopping
                && let Err(error) = finish_recording(stopping, &found)
            {
                token.cancel();
                let _ = events.unbounded_send((
                    AppEvent::TranscribeFailed {
                        session,
                        code: error,
                    },
                    None,
                ));
                return;
            }
            lock(&found).flushed_at = Some(std::time::Instant::now());
            let whole = |spec, token| {
                if !routing.settings.enabled {
                    return engine(spec, token);
                }
                match load {
                    Some(load) => routing.speech(load, spec, token, engine, None, |notice| {
                        lock(&found).remote_notice = Some(notice)
                    }),
                    None => JobOutcome::Failed(hushpen_engine::Failure::new(
                        hushpen_core::error::ENGINE_NO_MODEL,
                        "No speech model is selected.",
                    )),
                }
            };
            let outcome = match live.map(|job| {
                let mut outcome = job.finish(&token);
                if guessed && let JobOutcome::Done(done) = &mut outcome {
                    done.language = "und".into();
                }
                outcome
            }) {
                // A live job that failed (an older paired host, a lost connection) still has
                // the whole recording on disk: transcribe it the usual way.
                Some(JobOutcome::Failed(failure))
                    if failure.code != ENGINE_NO_SPEECH && !token.is_cancelled() =>
                {
                    log::warn!(
                        "{} live dictation failed, transcribing it whole",
                        failure.code
                    );
                    whole(spec, token)
                }
                Some(outcome) => outcome,
                None => whole(spec, token),
            };
            lock(&found).speech_at = Some(std::time::Instant::now());
            let event = match outcome {
                JobOutcome::Done(done) => {
                    {
                        let mut found = lock(&found);
                        found.segments = history::segments_of(&done);
                        found.decode_ms = Some(done.decode_ms);
                        if done.language != "und" {
                            found.language = Some(done.language);
                        }
                    }
                    AppEvent::Transcribed {
                        session,
                        text: done.text,
                    }
                }
                JobOutcome::Failed(failure) if failure.code == ENGINE_NO_SPEECH => {
                    AppEvent::Transcribed {
                        session,
                        text: String::new(),
                    }
                }
                JobOutcome::Failed(failure) => {
                    if routing.settings.enabled {
                        lock(&found).detail = Some(failure.detail.clone());
                    }
                    log::warn!(
                        "{} dictation job for session {session} failed",
                        failure.code
                    );
                    AppEvent::TranscribeFailed {
                        session,
                        code: failure_for(&failure.code).0,
                    }
                }
                JobOutcome::Cancelled => return,
            };
            let _ = events.unbounded_send((event, None));
        }));
        if let Err(error) = spawned {
            log::warn!("{ENGINE_CRASHED} could not start the transcription: {error}");
            if let Some(token) = self.run_of(session).cancel.take() {
                token.cancel();
            }
            self.run_of(session).detail =
                Some("Transcription could not start. The recording was kept.".into());
            queue.push_back(AppEvent::TranscribeFailed {
                session,
                code: ENGINE_CRASHED,
            });
        }
    }

    pub(super) fn save_row(
        &mut self,
        session: u64,
        status: RowStatus,
        text: Option<String>,
        code: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let run = self.run_of(session);
        run.ended = true;
        run.cancel_live();
        if status == RowStatus::Cancelled || code == Some(ENGINE_NO_SPEECH) {
            run.cancel_draft();
        }
        // Only a session that failed while it listened can still hold its recording here.
        if let Some(stopping) = run.stopping.take() {
            let _ = finish_recording(stopping, &run.found);
        }
        if let Some(ms) = lock(&run.found).duration_ms {
            run.pending.duration_ms = ms;
        }
        let command = run.command;
        if self.agent_session == Some(session) {
            // Agent answers leave no history row or recording.
            if let Some(wav) = self.run_of(session).wav.take() {
                let _ = std::fs::remove_file(wav);
            }
        } else if self.gate == KeyGate::Practice {
            let words = text.as_deref().is_some_and(|text| !text.trim().is_empty());
            if status == RowStatus::Done && words {
                // The words went to the setup window, so there is no paste to undo or learn from.
                self.record_history(session, status, &text, code, cx);
            } else if let Some(wav) = self.run_of(session).wav.take() {
                // A try with no words is not worth a row, nor its audio.
                let _ = std::fs::remove_file(wav);
            }
        } else {
            let saved = self.history_revision;
            self.record_history(session, status, &text, code, cx);
            if status == RowStatus::Done
                && !command
                && self.history_revision != saved
                && let Some(row_id) = self.last_row.clone()
            {
                let noted = self.run_of(session).note.saved.is_some();
                self.note_row(session, &row_id, text.as_deref());
                if noted {
                    // Nothing was typed, so there is no paste to undo or to learn from.
                    self.undo = None;
                } else {
                    let ai_text = self.ai_text_of(session);
                    self.offer_undo(session, row_id.clone(), ai_text.as_deref());
                    if let Some(pasted) = &text {
                        self.hint_real_words(&row_id, pasted);
                        self.watch_paste(session, row_id, pasted);
                    }
                }
            }
        }
        // An undo offer now owns its receipt. History keeps no copy of the original field.
        self.run_of(session).draft = None;
        match status {
            RowStatus::Done => {
                self.transcript = text.unwrap_or_default();
                let language = lock(&self.run_of(session).found).language.clone();
                self.language = language;
                self.result = Some(Phase::Done);
                self.last_result = Some("done");
                self.copy_notice(session);
                log::info!(
                    "DICTATION_DONE session={session} chars={}",
                    self.transcript.chars().count()
                );
            }
            RowStatus::Cancelled | RowStatus::Failed => {}
        }
    }

    pub(super) fn notify(&mut self, session: u64, code: &'static str) {
        let message = self
            .take_detail(session)
            .unwrap_or_else(|| failure_for(code).1.to_owned());
        self.notice = Some(Notice { code, message });
        let result = if code == ENGINE_NO_SPEECH {
            Phase::NoSpeech
        } else {
            Phase::Failed
        };
        self.result = Some(result);
        self.last_result = Some(result.key());
    }

    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        // The worker thread moves the AI phase without telling the views.
        let ai = self.ai_phase();
        if ai != self.shown_ai {
            self.shown_ai = ai;
            cx.notify();
        }
        self.watch_undo(cx);
        self.watch_learn(cx);
        self.watch_notes(cx);
        if self.machine.state() != State::Idle || self.machine.holds() {
            let _ = self.dispatch(AppEvent::Tick, cx);
        }
    }

    /// Whether the tick has nothing to watch: no session, no hold, no undo offer, and no AI
    /// phase on show. The tick loop then sleeps until the controller changes.
    pub(super) fn rests(&self) -> bool {
        self.machine.state() == State::Idle
            && !self.machine.holds()
            && self.undo.is_none()
            && self.shown_ai.is_none()
            && !self.learning()
            && self.note_offer.is_none()
    }

    /// Hook events for the state change, and the Esc grab that follows the session.
    pub(super) fn record(&mut self, before: State) {
        let state = self.machine.state();
        if state != before {
            hook::record_event("pipeline", state.key());
        }
        let phase = self.phase();
        if phase != self.last_phase {
            self.last_phase = phase;
            let detail = match (phase, &self.notice) {
                (Phase::Failed, Some(notice)) => format!("failed {}", notice.code),
                _ => phase.key().to_owned(),
            };
            hook::record_event("dictation", &detail);
        }
        if matches!(
            state,
            State::Idle | State::Done | State::Failed | State::Cancelled
        ) {
            self.selection = None;
        }
        self.sync_escape();
    }

    /// Esc belongs to Hushpen while a session runs or a shortcut reading plays, and to the
    /// focused app otherwise.
    pub(super) fn sync_escape(&mut self) {
        let take_escape = self.machine.state().takes_escape() || self.reading;
        if take_escape != self.esc_taken {
            self.esc_taken = take_escape;
            if let Some(session_active) = &self.session_active {
                session_active(take_escape);
            }
        }
    }

    /// The microphone failed under a running dictation. The audio so far stays on disk.
    pub(super) fn mic_changed(&mut self, cx: &mut Context<Self>) {
        if self.machine.state() == State::Listening
            && self.mic.read(cx).state() != CaptureState::Listening
        {
            let detail = self.mic.read(cx).notice().map_or_else(
                || "Recording stopped because of an error.".to_owned(),
                |notice| notice.message.clone(),
            );
            let session = self.machine.session();
            self.run_of(session).detail = Some(detail);
            let _ = self.dispatch(
                AppEvent::CaptureError {
                    code: CAPTURE_FAILED,
                },
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn poll_problem(&mut self, cx: &mut Context<Self>) {
        let current = (self.engine.problem)();
        if current != self.problem {
            self.problem = current;
            cx.notify();
        }
    }
}

/// Finishes the WAV of a stopped recording and notes its length. A failure says why on the
/// notice and gives the code for the session.
fn finish_recording(
    stopping: crate::mic::Detached,
    found: &Mutex<Found>,
) -> Result<(), &'static str> {
    match stopping.finish() {
        Ok(finished) => {
            lock(found).duration_ms = Some(i64::try_from(finished.duration_ms).unwrap_or(0));
            Ok(())
        }
        Err(error) => {
            log::warn!("{error}");
            lock(found).detail = Some(mic::stop_message(&error));
            Err(error.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_say_the_language_when_nothing_else_does() {
        for model in [
            "cohere-transcribe-2-nano-q8_0",
            "parakeet-v3-q4_k",
            "nemotron-labs-unified-asr-0.6b-q8_0",
            // TinyASR names the language it heard; this is the case where it names none.
            "tinyasr-en",
        ] {
            let language = |text: &str| text_language(Some("und".into()), "auto", model, text);
            assert_eq!(language("We meet at ten tomorrow."), "en", "{model}");
            assert_eq!(language("I was late."), "en", "{model}");
            assert_eq!(language("Wir treffen uns morgen um zehn."), "", "{model}");
        }
        // A named language wins over the words.
        assert_eq!(text_language(Some("de".into()), "auto", "", "hello"), "de");
        assert_eq!(text_language(None, "fr", "", "hello"), "fr");
        assert_eq!(text_language(None, "auto:de,en", "", "Call me back."), "en");
        assert_eq!(
            text_language(Some("en".into()), "de", "", "Let me in."),
            "en"
        );
        assert_eq!(text_language(None, "en", "", "Let me in."), "en");
    }

    #[test]
    fn the_model_limit_grows_with_the_dictated_words() {
        assert_eq!(model_timeout(Duration::ZERO, "one two"), Duration::ZERO);
        let base = Duration::from_secs(3);
        assert_eq!(model_timeout(base, ""), base);
        assert_eq!(
            model_timeout(base, "one two three"),
            Duration::from_millis(3_120)
        );
        // A 100-word paragraph gets 7 s: a CPU server needed up to 5.1 s for one.
        assert_eq!(
            model_timeout(base, &"word ".repeat(100)),
            Duration::from_secs(7)
        );
    }
}
