//! Execute requests on the desktop's existing model workers.
use super::*;
use crate::{
    ai_cleanup::{self, Attempt, Cleaner, HostCleaner},
    controller::{Controller, Phase},
    flow_bar::{self, FlowBar, SharedHost},
    llm_host::LlmHost,
    read_aloud::ReadAloud,
    storage::Storage,
    tts_host::VoiceModel,
};
use futures::StreamExt;
use gpui_kit::{App, Entity};
use hushpen_core::{dictation::AppEvent, onboarding::KeyGate};
use hushpen_engine::{EngineClient, ImportSpec, JobOutcome};
use hushpen_speech::{SAMPLE_RATE, SpeechEvent, TextFormat, prepare, synthesize};
use hushpen_store::history;
use std::rc::Rc;

pub struct Desktop {
    pub(crate) storage: Rc<Storage>,
    pub(crate) engine: EngineClient,
    pub(crate) llm: Rc<LlmHost>,
    pub(crate) read: Option<Entity<ReadAloud>>,
    pub(crate) controller: Entity<Controller>,
    pub(crate) bar: Entity<FlowBar>,
    pub(crate) host: SharedHost,
}
type Job = Box<dyn FnOnce() -> Answer + Send>;
fn upload_dir(root: &Path) -> io::Result<PathBuf> {
    let dir = root.join("cache/agents");
    if dir.is_symlink() || root.join("cache").is_symlink() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    }
    for item in fs::read_dir(&dir)? {
        let item = item?;
        if item.file_type()?.is_file() {
            fs::remove_file(item.path())?;
        }
    }
    Ok(dir)
}
#[cfg(test)]
#[test]
fn agents_upload_sweep_is_scoped() {
    let t = tempfile::tempdir().unwrap();
    let dir = upload_dir(t.path()).unwrap();
    fs::write(dir.join("upload_previous.wav"), b"test").unwrap();
    fs::write(t.path().join("cache/keep"), b"keep").unwrap();
    upload_dir(t.path()).unwrap();
    assert!(dir.read_dir().unwrap().next().is_none());
    assert!(t.path().join("cache/keep").exists());
}
impl Desktop {
    pub(crate) fn attach(self, cx: &mut App) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let file = self.storage.data.config_dir().join("agents.access");
        if self.storage.data.root().join("cache/agents").exists() {
            let _ = upload_dir(self.storage.data.root());
        }
        let dir = self.storage.data.history_dir();
        *lock(&LOG_DIR) = Some(dir.clone());
        *lock(&DATA) = Some(self.storage.data.clone());
        let timer = cx.background_executor().clone();
        cx.background_executor()
            .spawn(async move {
                loop {
                    let _ = agent_log::expire(&dir, now());
                    timer.timer(Duration::from_secs(3600)).await;
                }
            })
            .detach();
        self.storage
            .settings
            .watch_agents(move |values| configure(values, &file, &tx));
        cx.on_app_quit(|_| {
            *lock(&SERVER) = Err(OFF.into());
            async {}
        })
        .detach();
        cx.observe(&self.controller, |c, cx| {
            let c = c.read(cx);
            if c.phase().busy()
                && !c.agent_listening()
                && let Ok(server) = lock(&SERVER).as_mut()
            {
                server.make_way()
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Some(Work {
                request,
                reply,
                token,
            }) = rx.next().await
            {
                let ask = matches!(request, Request::Speech(_, _, _, true));
                let job = cx.update(|cx| self.job(request, token.clone(), cx));
                let mut result = match job {
                    Ok(job) => cx.background_executor().spawn(async move { job() }).await,
                    Err(e) => Err(e),
                };
                if ask && result.is_ok() && !token.is_cancelled() {
                    cx.update(|cx| {
                        self.bar.update(cx, |bar, _| bar.agent_prompt = true);
                        flow_bar::wake(cx);
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    result = cx.update(|cx| self.start_answer(&token, cx));
                    if result.is_ok() {
                        let start = Instant::now();
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(40))
                                .await;
                            if let Some(answer) = cx.update(|cx| {
                                self.answer(
                                    token.is_cancelled()
                                        || start.elapsed() > Duration::from_secs(120),
                                    cx,
                                )
                            }) {
                                result = answer;
                                break;
                            }
                        }
                    }
                    cx.update(|cx| {
                        self.bar.update(cx, |bar, _| bar.agent_prompt = false);
                        flow_bar::wake(cx);
                    });
                }
                let _ = reply.send(result);
            }
        })
        .detach()
    }
    fn visible(&self, cx: &App) -> bool {
        self.bar.read(cx).is_visible()
            && !self.bar.read(cx).painted_clear()
            && self.host.borrow().window().is_some()
    }
    fn start_answer(&self, token: &CancelToken, cx: &mut App) -> Answer {
        if token.is_cancelled() || !self.visible(cx) {
            return Err(error(503, "The recording pill must be visible."));
        }
        self.controller.update(cx, |c, cx| {
            if c.phase().busy()
                || c.in_flight()
                || !c.can_record(cx)
                || c.gate() != KeyGate::Open
                || c.no_microphone(cx)
            {
                return Err(WAIT);
            }
            c.agent_start = true;
            let started = c.dispatch(AppEvent::FlowBarClick, cx);
            c.agent_start = false;
            if started.is_err() || !c.agent_listening() || c.phase() != Phase::Listening {
                return Err(CANCEL);
            }
            Ok(Body::default())
        })
    }
    fn answer(&self, cancel: bool, cx: &mut App) -> Option<Answer> {
        let visible = self.visible(cx);
        self.controller.update(cx, |c, cx| {
            // The user dictates now.
            if !c.agent_listening() {
                c.agent_answer = None;
                return Some(Err(WAIT));
            }
            if cancel || (!visible && c.phase() == Phase::Listening) {
                let _ = c.dispatch(AppEvent::Esc, cx);
                c.agent_answer = None;
                return Some(Err(CANCEL));
            }
            if c.phase().busy() {
                return None;
            }
            Some(c.agent_answer.take().map_or(Err(CANCEL), text_answer))
        })
    }
    fn job(&self, request: Request, token: Arc<CancelToken>, cx: &App) -> Result<Job, Error> {
        let controller = self.controller.read(cx);
        if token.is_cancelled()
            || self.storage.moving.get()
            || controller.phase().busy()
            || controller.in_flight()
        {
            return Err(WAIT);
        }
        match request {
            Request::Audio(bytes, ext, language, format) => {
                let engine = self.engine.clone();
                let root = self.storage.data.root().to_owned();
                Ok(Box::new(move || {
                    let folder = upload_dir(&root).map_err(|_| UNAVAILABLE)?;
                    let file = tempfile::Builder::new()
                        .prefix("upload_")
                        .suffix(&format!(".{ext}"))
                        .tempfile_in(folder)
                        .map_err(|_| UNAVAILABLE)?
                        .into_temp_path();
                    hushpen_store::atomic::write_private(&file, &bytes, 0o600)
                        .map_err(|_| UNAVAILABLE)?;
                    if token.is_cancelled() {
                        return Err(CANCEL);
                    }
                    let handle = engine.import(
                        ImportSpec {
                            path: file.to_path_buf(),
                            language,
                            prompt: None,
                            translate: false,
                        },
                        None,
                    );
                    let id = handle.id();
                    token.on_cancel(move || engine.cancel(id));
                    match handle.wait_timeout(Duration::from_secs(300)) {
                        Some(JobOutcome::Done(done)) => {
                            format.answer(done.text.trim(), &done.language, done.audio_ms)
                        }
                        Some(JobOutcome::Cancelled) => Err(CANCEL),
                        Some(JobOutcome::Failed(f)) if f.code == "IMPORT_AGENT_LIMIT" => {
                            Err(error(413, "Agent audio is limited to ten minutes."))
                        }
                        Some(JobOutcome::Failed(_)) => Err(UNAVAILABLE),
                        None => {
                            handle.cancel();
                            Err(error(503, "Transcription timed out."))
                        }
                    }
                }))
            }
            Request::History(query) => {
                let path = self.storage.data.database_path();
                Ok(Box::new(move || {
                    let value = history::agent_results(&path, query.as_deref())
                        .map_err(|_| error(503, "History is unavailable."))?;
                    json_answer(value)
                }))
            }
            Request::Clean(input) => {
                let text = controller.rule_cleanup(&input);
                let cleaner = HostCleaner::of(&self.llm, ai_cleanup::profile(&self.storage));
                Ok(Box::new(move || {
                    let Some(cleaner) = cleaner else {
                        return text_answer(text);
                    };
                    cleaner
                        .prepare(&token, &Default::default())
                        .map_err(|_| UNAVAILABLE)?;
                    match cleaner.clean(&text, &[], Duration::from_secs(90), &token) {
                        Attempt::Done(text) => text_answer(text),
                        _ => Err(UNAVAILABLE),
                    }
                }))
            }
            Request::Speech(input, voice, speed, ask) => {
                let read = self.read.as_ref().ok_or(UNAVAILABLE)?.read(cx);
                if read.playing() {
                    return Err(WAIT);
                }
                let model = read.model();
                let voice = if stock_voice(model, &voice) {
                    voice
                } else if voice == "default" || OPENAI_VOICES.contains(&voice.as_str()) {
                    read.spoken_voice()
                } else {
                    return Err(error(400, "Unknown voice for the selected model."));
                };
                let speed = speed.unwrap_or_else(|| read.speed());
                let engine = self.storage.voice_models.engine(model);
                Ok(Box::new(move || {
                    let text = prepare(&input, TextFormat::Plain).map_err(|_| BAD)?;
                    let stream = synthesize(engine, text, Some(voice), speed);
                    let mut samples = Vec::new();
                    let start = Instant::now();
                    loop {
                        if token.is_cancelled() || start.elapsed() > Duration::from_secs(150) {
                            stream.cancel();
                            return Err(CANCEL);
                        }
                        match stream.events().recv_timeout(Duration::from_millis(50)) {
                            Ok(SpeechEvent::Audio { samples: chunk, .. }) => {
                                if samples.len() + chunk.len() > SAMPLE_RATE as usize * 300 {
                                    stream.cancel();
                                    return Err(TOO_BIG);
                                }
                                samples.extend(chunk)
                            }
                            Ok(SpeechEvent::Done) => break,
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            _ => return Err(UNAVAILABLE),
                        }
                    }
                    if samples.is_empty() {
                        return Err(UNAVAILABLE);
                    }
                    if ask {
                        play(samples, &token)?;
                        Ok(Body::default())
                    } else {
                        wav(samples)
                    }
                }))
            }
        }
    }
}
/// Tools made for OpenAI must name one of these. They get the voice that the user chose.
const OPENAI_VOICES: [&str; 11] = [
    "alloy", "ash", "ballad", "coral", "echo", "fable", "nova", "onyx", "sage", "shimmer", "verse",
];
fn stock_voice(model: VoiceModel, id: &str) -> bool {
    match model {
        VoiceModel::Kokoro => hushpen_core::kokoro::find_voice(id).is_some(),
        VoiceModel::Phonon => hushpen_core::phonon::find_voice(id).is_some(),
        VoiceModel::NeuTts => hushpen_core::neutts::find_voice(id).is_some(),
    }
}
pub(super) fn play(samples: Vec<f32>, token: &CancelToken) -> Result<(), Error> {
    let mut player =
        hushpen_audio::Player::from_samples(SAMPLE_RATE, samples).map_err(|_| UNAVAILABLE)?;
    let start = Instant::now();
    player.play();
    while player.is_playing() {
        if token.is_cancelled()
            || start.elapsed() > Duration::from_millis(player.duration_ms() + 5000)
        {
            return Err(CANCEL);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if player.error().is_some() {
        return Err(error(503, "Could not play speech."));
    }
    Ok(())
}
fn wav(samples: Vec<f32>) -> Answer {
    let mut buf = io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut buf,
        hound::WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .map_err(|_| UNAVAILABLE)?;
    for sample in samples {
        writer
            .write_sample((sample.clamp(-1., 1.) * 32767.) as i16)
            .map_err(|_| UNAVAILABLE)?;
    }
    writer.finalize().map_err(|_| UNAVAILABLE)?;
    Ok(Body {
        kind: "audio/wav",
        bytes: buf.into_inner(),
    })
}
