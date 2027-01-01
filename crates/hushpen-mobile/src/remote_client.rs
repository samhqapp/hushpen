use crate::cancels::{Cancels, Watch};
use crate::clean_pieces::{clean_parts, clean_pieces};
use crate::local_cleanup::piece_failure;
use crate::system_llm::{check_edit, edit_max_tokens, edited, result, tuned};
use crate::{CleanupOptions, CleanupParts, CleanupResult, MobileError, Transcript, lock};
use hushpen_core::catalog;
use hushpen_core::cleanup::{guard, outcome::Outcome};
use hushpen_core::idle::Idle;
use hushpen_core::llm_prompt::{PromptFamily, Target, Tuned, cleanup_prompt};
use hushpen_engine::{
    EngineClient, EngineLog, JobOutcome, Link, LlmClient, LlmOutcome, LlmSpec, LlmWork, LoadSpec,
    RemoteSpec, Timing, TranscribeSpec,
};
use hushpen_remote::{Identity, QrPayload, RemoteStream, Resolver, Session, WorkerKind};
use hushpen_store::secrets::Secrets;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod sync;
pub use sync::{SyncPhase, SyncStatus};

// Secrets keeps a snapshot. Serialize read-modify-write across client instances
// so saving a sync code cannot overwrite a newly created pairing identity.
static CONFIG_WRITE: Mutex<()> = Mutex::new(());

/// What a computer answers for a model that its Hushpen does not have in the catalog.
const UNKNOWN_TO_HOST: &str = "not in the host catalog";
const DEFAULT_PORT: u16 = 47321;
const PAIR_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const LOAD_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 5 * 60 });
const SPEECH_TIMEOUT: Duration = Duration::from_secs(180);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteDesktop {
    pub id: String,
    pub name: String,
    pub address: String,
}

#[derive(Clone)]
struct Saved {
    name: String,
    address: String,
    key: [u8; 32],
}

impl Saved {
    fn id(&self) -> String {
        hex(&self.key)
    }

    fn desktop(&self) -> RemoteDesktop {
        RemoteDesktop {
            id: self.id(),
            name: self.name.clone(),
            address: self.address.clone(),
        }
    }
}

#[derive(uniffi::Object)]
pub struct RemoteClient {
    data: PathBuf,
    file: PathBuf,
    identity: Identity,
    resolver: Resolver,
    saved: Mutex<Vec<Saved>>,
    speech: Mutex<Option<Speech>>,
    cleanups: Cancels,
    sync: Arc<Mutex<SyncStatus>>,
}

struct Speech {
    token: Arc<()>,
    client: Option<EngineClient>,
}

fn hex(key: &[u8; 32]) -> String {
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut key = [0u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(key)
}

fn read(file: &Path) -> Result<Vec<Saved>, MobileError> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(MobileError::failed(error)),
    };
    let entries: Vec<Value> = serde_json::from_str(&text).map_err(MobileError::failed)?;
    let invalid = || MobileError::failed("Could not read the saved computers.");
    entries
        .iter()
        .map(|entry| {
            Ok(Saved {
                name: entry["name"].as_str().ok_or_else(invalid)?.to_owned(),
                address: entry["address"].as_str().ok_or_else(invalid)?.to_owned(),
                key: entry["key"].as_str().and_then(unhex).ok_or_else(invalid)?,
            })
        })
        .collect()
}

fn address_of(typed: &str) -> Result<String, MobileError> {
    let typed = typed.trim();
    if typed.is_empty() || typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(MobileError::invalid(
            "Enter the address of the computer, such as 192.168.1.20.",
        ));
    }
    let has_port = typed.rsplit_once(':').is_some_and(|(host, port)| {
        // The last group of a bare IPv6 address, such as fd00::1:20, is not a port.
        let whole = !host.contains(':') || (host.starts_with('[') && host.ends_with(']'));
        port.parse::<u16>().is_ok() && whole
    });
    Ok(if has_port {
        typed.to_owned()
    } else if typed.contains(':') {
        format!("[{}]:{DEFAULT_PORT}", typed.trim_matches(['[', ']']))
    } else {
        format!("{typed}:{DEFAULT_PORT}")
    })
}

fn clean_name(name: &str, fallback: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    let name = name.trim();
    if name.is_empty() {
        fallback.to_owned()
    } else {
        name.to_owned()
    }
}

#[uniffi::export]
impl RemoteClient {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data_dir);
        if !data.is_absolute() {
            return Err(MobileError::invalid("data folder must be absolute"));
        }
        let config = data.join("config");
        let _guard = lock(&CONFIG_WRITE);
        let secrets = Secrets::open(&config).map_err(MobileError::failed)?;
        let identity = match secrets.noise_private_key() {
            Some(private) => Identity::from_private(private),
            None => Identity::generate().and_then(|identity| {
                secrets
                    .set_noise_private_key(&identity.private())
                    .map_err(std::io::Error::other)?;
                Ok(identity)
            }),
        }
        .map_err(MobileError::failed)?;
        let file = config.join("desktops.json");
        Ok(Arc::new(Self {
            sync: sync::shared_status(&data),
            data,
            saved: Mutex::new(read(&file)?),
            file,
            identity,
            resolver: Resolver::default(),
            speech: Mutex::new(None),
            cleanups: Cancels::new(),
        }))
    }

    pub fn desktops(&self) -> Vec<RemoteDesktop> {
        lock(&self.saved).iter().map(Saved::desktop).collect()
    }

    pub fn pair_code(
        &self,
        code: String,
        address: String,
        name: String,
    ) -> Result<RemoteDesktop, MobileError> {
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        if code.len() != 8 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(MobileError::invalid("Enter the 8-digit code."));
        }
        let address = address_of(&address)?;
        let session = RemoteStream::connect_code(
            address.clone(),
            &self.identity,
            &code,
            PAIR_TIMEOUT,
            &self.resolver,
        )
        .map_err(|_| {
            MobileError::failed(
                "The code did not pair. Check the code and the address, and keep pairing open on the computer.",
            )
        })?;
        self.keep(session, address, &name)
    }

    pub fn pair_qr(&self, payload: String, name: String) -> Result<RemoteDesktop, MobileError> {
        let offer = QrPayload::parse(&payload).map_err(|_| {
            MobileError::invalid("This is not a Hushpen pairing code, or it expired.")
        })?;
        let host = offer.host.trim_matches(['[', ']']);
        let address = address_of(&if host.contains(':') {
            format!("[{host}]:{}", offer.port)
        } else {
            format!("{host}:{}", offer.port)
        })?;
        let session = RemoteStream::connect_qr(
            address.clone(),
            &self.identity,
            &offer,
            PAIR_TIMEOUT,
            &self.resolver,
        )
        .map_err(|_| {
            MobileError::failed(
                "The computer did not answer. Stay on the same network and try again.",
            )
        })?;
        self.keep(session, address, &name)
    }

    pub fn rename(&self, id: String, name: String) -> Result<(), MobileError> {
        self.update(|saved| {
            let entry = saved
                .iter_mut()
                .find(|entry| entry.id() == id)
                .ok_or_else(|| MobileError::invalid("the computer was not found"))?;
            entry.name = clean_name(&name, &entry.name);
            Ok(())
        })
    }

    pub fn forget(&self, id: String) -> Result<(), MobileError> {
        self.release();
        self.update(|saved| {
            saved.retain(|entry| entry.id() != id);
            Ok(())
        })
    }

    pub fn ping(&self, id: String) -> Result<u32, MobileError> {
        let start = Instant::now();
        drop(self.connect(&id)?);
        Ok(u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX))
    }

    pub fn transcribe(
        &self,
        id: String,
        wav_path: String,
        model_id: String,
        language: Option<String>,
        prompt: Option<String>,
    ) -> Result<Transcript, MobileError> {
        let run = |model: &str| {
            self.transcribe_with_model(&id, &wav_path, model, language.as_deref(), prompt.clone())
        };
        match run(&model_id) {
            // A computer with an older Hushpen does not know TinyASR.
            Err(error)
                if error.to_string().contains(UNKNOWN_TO_HOST)
                    && catalog::embedded()
                        .whisper(&model_id)
                        .is_some_and(catalog::ModelEntry::is_tinyasr) =>
            {
                run(catalog::SPEECH_NANO)
            }
            outcome => outcome,
        }
    }

    pub fn cancel(&self) {
        self.release();
    }

    pub fn cleanup(
        &self,
        id: String,
        raw: String,
        options: CleanupOptions,
        prompt: String,
    ) -> Result<CleanupResult, MobileError> {
        let tuned = tuned(&options, prompt)?;
        let english = options.english(&raw, None);
        let watch = self.cleanups.watch();
        clean_pieces(&raw, &options, |piece| {
            Ok(self.clean_piece(&id, piece, &tuned, watch, english))
        })
    }

    /// Cleans selected text part by part, as [`crate::SystemCleanup::clean_parts`] does.
    pub fn cleanup_parts(
        &self,
        id: String,
        raw: String,
        options: CleanupOptions,
        prompt: String,
        parts: Arc<dyn CleanupParts>,
    ) -> Result<CleanupResult, MobileError> {
        let tuned = tuned(&options, prompt)?;
        let english = hushpen_core::language::reads_as_english(&raw);
        let watch = self.cleanups.watch();
        clean_parts(
            &raw,
            |piece| Ok(self.clean_piece(&id, piece, &tuned, watch, english)),
            || watch.cancelled(),
            parts.as_ref(),
        )
    }

    /// Ends the cleanup that runs now, with the outcome `timeout`.
    pub fn cancel_cleanup(&self) {
        self.cleanups.cancel();
    }

    pub fn rewrite(
        &self,
        id: String,
        text: String,
        instruction: String,
    ) -> Result<CleanupResult, MobileError> {
        check_edit(&text, &instruction)?;
        let (file, family) =
            model(true).ok_or_else(|| MobileError::failed("no model can edit text"))?;
        let work = LlmWork::Command {
            instruction,
            max_tokens: edit_max_tokens(&text),
            selection: text.clone(),
        };
        let done = self
            .llm(&id, file, family, work, self.cleanups.watch())
            .map_err(|(_, problem)| problem)?;
        match done {
            LlmOutcome::Done(done) => Ok(edited(text, &done.text)),
            LlmOutcome::Failed(failure) => Err(MobileError::failed(failure.detail)),
            LlmOutcome::Cancelled => Err(MobileError::failed("The edit was cancelled.")),
        }
    }
}

fn model(edits: bool) -> Option<(String, PromptFamily)> {
    catalog::embedded().llm.iter().find_map(|entry| {
        let file = entry.files.first()?.file.clone();
        let family = PromptFamily::from_model_name(&file)?;
        (family.follows_instructions() == edits).then_some((file, family))
    })
}

impl RemoteClient {
    fn transcribe_with_model(
        &self,
        id: &str,
        wav_path: &str,
        model_id: &str,
        language: Option<&str>,
        prompt: Option<String>,
    ) -> Result<Transcript, MobileError> {
        let wav_path = PathBuf::from(wav_path);
        if !wav_path.is_absolute() || !wav_path.is_file() {
            return Err(MobileError::invalid(
                "recording must be an absolute file path",
            ));
        }
        let entry = catalog::embedded()
            .whisper(model_id)
            .ok_or_else(|| MobileError::invalid("unknown speech model"))?;
        let file = entry
            .files
            .first()
            .ok_or_else(|| MobileError::failed("model has no file"))?;
        let language = hushpen_engine::dictation_language(
            model_id,
            language
                .filter(|code| entry.supports_language(code))
                .unwrap_or(hushpen_core::language::AUTO),
        );
        let token = self.begin_speech()?;
        let stream = match self.connect(id) {
            Ok(stream) => stream,
            Err(error) => {
                return Err(if self.end_speech(&token) {
                    error
                } else {
                    MobileError::failed("dictation cancelled")
                });
            }
        };
        let client = {
            let mut speech = lock(&self.speech);
            let call = speech
                .as_mut()
                .filter(|call| Arc::ptr_eq(&call.token, &token))
                .ok_or_else(|| MobileError::failed("dictation cancelled"))?;
            let client = EngineClient::start_link(
                Link::Remote(RemoteSpec::new(stream, WorkerKind::Speech)),
                Timing::default(),
                EngineLog::discard(),
            );
            call.client = Some(client.clone());
            client
        };
        let loaded = client
            .load_model(LoadSpec {
                path: PathBuf::from(&file.file),
                gpu: true,
                threads: 4,
                idle: Idle::KEEP,
                keep: false,
            })
            .wait_timeout(LOAD_TIMEOUT);
        let outcome = match loaded {
            Some(Ok(_)) => {
                let job = client.transcribe(TranscribeSpec {
                    wav_path,
                    language,
                    prompt,
                });
                match job.wait_timeout(SPEECH_TIMEOUT) {
                    Some(JobOutcome::Done(done)) => Ok(Transcript {
                        text: done.text,
                        language: done.language,
                        audio_ms: done.audio_ms,
                    }),
                    Some(JobOutcome::Cancelled) => Err(MobileError::failed("dictation cancelled")),
                    Some(JobOutcome::Failed(failure))
                        if failure.code == hushpen_core::error::ENGINE_NO_SPEECH =>
                    {
                        Ok(Transcript {
                            text: String::new(),
                            language: String::new(),
                            audio_ms: 0,
                        })
                    }
                    Some(JobOutcome::Failed(failure)) => Err(MobileError::failed(failure.detail)),
                    None => {
                        job.cancel();
                        Err(MobileError::failed("The computer took too long."))
                    }
                }
            }
            Some(Err(failure)) => Err(MobileError::failed(format!(
                "The computer could not load the speech model: {}",
                failure.detail
            ))),
            None => Err(MobileError::failed(
                "The computer did not load the speech model in time.",
            )),
        };
        if !self.end_speech(&token) {
            return Err(MobileError::failed("dictation cancelled"));
        }
        client.shutdown();
        outcome
    }

    fn clean_piece(
        &self,
        id: &str,
        piece: &str,
        tuned: &Tuned,
        watch: Watch<'_>,
        english: bool,
    ) -> CleanupResult {
        let rule = piece.to_owned();
        // Only the instruction-following model on the computer is multilingual.
        let Some((file, family)) = model(!english) else {
            return result(rule, Outcome::Unavailable);
        };
        let work = LlmWork::Cleanup {
            system: cleanup_prompt(Target::Local(family), tuned, &[]).job_system(),
            user: rule.clone(),
            max_tokens: 512,
            limit_reply: true,
        };
        let done = self.llm(id, file, family, work, watch);
        match done {
            _ if watch.cancelled() => result(rule, Outcome::Timeout),
            Ok(LlmOutcome::Done(done)) => match guard::check(&rule, &done.text) {
                Ok(text) => result(text, Outcome::Used),
                Err(_) => result(rule, Outcome::GuardRejected),
            },
            Ok(LlmOutcome::Failed(failure)) => result(rule, piece_failure(&failure.code)),
            Ok(LlmOutcome::Cancelled) => result(rule, Outcome::Unavailable),
            Err((outcome, _)) => result(rule, outcome),
        }
    }

    fn update(
        &self,
        edit: impl FnOnce(&mut Vec<Saved>) -> Result<(), MobileError>,
    ) -> Result<(), MobileError> {
        let mut saved = lock(&self.saved);
        let mut next = saved.clone();
        edit(&mut next)?;
        let value: Vec<Value> = next
            .iter()
            .map(|entry| json!({"name": entry.name, "address": entry.address, "key": entry.id()}))
            .collect();
        let temporary = self.file.with_extension("json.tmp");
        std::fs::write(&temporary, Value::Array(value).to_string()).map_err(MobileError::failed)?;
        std::fs::rename(&temporary, &self.file).map_err(MobileError::failed)?;
        *saved = next;
        Ok(())
    }

    fn keep(
        &self,
        session: Session,
        address: String,
        name: &str,
    ) -> Result<RemoteDesktop, MobileError> {
        let entry = Saved {
            name: clean_name(
                name,
                &clean_name(
                    session.computer_name.as_deref().unwrap_or_default(),
                    "Computer",
                ),
            ),
            address,
            key: session.peer_key,
        };
        drop(session);
        self.update(|saved| {
            saved.retain(|other| other.key != entry.key);
            saved.push(entry.clone());
            Ok(())
        })?;
        Ok(entry.desktop())
    }

    fn begin_speech(&self) -> Result<Arc<()>, MobileError> {
        let mut speech = lock(&self.speech);
        if speech.is_some() {
            return Err(MobileError::failed("speech engine is busy"));
        }
        let token = Arc::new(());
        *speech = Some(Speech {
            token: token.clone(),
            client: None,
        });
        Ok(token)
    }

    // A cancelled call can finish after the next one has connected.
    fn end_speech(&self, token: &Arc<()>) -> bool {
        lock(&self.speech)
            .take_if(|call| Arc::ptr_eq(&call.token, token))
            .is_some()
    }

    /// Ends a running call. Waiting for its end can take a second, and the phones cancel on the
    /// thread that draws, so another thread waits.
    fn release(&self) {
        let call = lock(&self.speech).take();
        if let Some(client) = call.and_then(|call| call.client) {
            let worker = client.clone();
            if std::thread::Builder::new()
                .spawn(move || worker.shutdown())
                .is_err()
            {
                client.shutdown();
            }
        }
    }

    fn connect(&self, id: &str) -> Result<RemoteStream, MobileError> {
        let entry = lock(&self.saved)
            .iter()
            .find(|entry| entry.id() == id)
            .cloned()
            .ok_or_else(|| MobileError::invalid("the computer was not found"))?;
        RemoteStream::connect(
            entry.address,
            &self.identity,
            entry.key,
            None,
            CONNECT_TIMEOUT,
            &self.resolver,
        )
        .map(|session| session.stream)
        .map_err(|_| MobileError::failed(format!("{} could not be reached.", entry.name)))
    }

    /// Fails with the outcome for a cleanup, and with words for a person.
    fn llm(
        &self,
        id: &str,
        file: String,
        family: PromptFamily,
        work: LlmWork,
        watch: Watch<'_>,
    ) -> Result<LlmOutcome, (Outcome, MobileError)> {
        if watch.cancelled() {
            return Ok(LlmOutcome::Cancelled);
        }
        let stream = self
            .connect(id)
            .map_err(|problem| (Outcome::Unavailable, problem))?;
        let client = LlmClient::start_link(
            Link::Remote(RemoteSpec::new(stream, WorkerKind::Cleanup)),
            Timing::llm(),
            EngineLog::discard(),
        );
        let spec = LlmSpec {
            family: Some(family.as_str().into()),
            gpu: true,
            ..LlmSpec::new(PathBuf::from(file))
        };
        let load = client.load_model(spec);
        let outcome = match watch.wait(LOAD_TIMEOUT, |time| load.wait_timeout(time)) {
            Some(Ok(_)) => {
                let job = client.run(work);
                watch
                    .wait(CLEANUP_TIMEOUT, |time| job.wait_timeout(time))
                    .ok_or_else(|| {
                        job.cancel();
                        let problem = MobileError::failed("The computer took too long.");
                        (Outcome::Timeout, problem)
                    })
            }
            Some(Err(failure)) => {
                let problem = MobileError::failed(format!(
                    "The computer could not load the AI model: {}",
                    failure.detail
                ));
                Err((Outcome::Unavailable, problem))
            }
            None => {
                let problem =
                    MobileError::failed("The computer did not load the AI model in time.");
                Err((Outcome::Timeout, problem))
            }
        };
        client.shutdown();
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_remote::test_computer::TestComputer;

    #[test]
    fn failed_desktop_writes_leave_the_saved_list_unchanged() {
        let folder = tempfile::tempdir().unwrap();
        let client = RemoteClient::new(folder.path().to_string_lossy().into()).unwrap();
        let id = hex(&[1; 32]);
        lock(&client.saved).push(Saved {
            name: "Desk".into(),
            address: "localhost".into(),
            key: [1; 32],
        });
        std::fs::create_dir(client.file.with_extension("json.tmp")).unwrap();
        assert!(client.rename(id.clone(), "New".into()).is_err());
        assert!(client.forget(id).is_err());
        assert_eq!(client.desktops()[0].name, "Desk");
        std::fs::write(&client.file, "[{}]").unwrap();
        assert!(read(&client.file).is_err());
    }

    #[test]
    fn a_cancelled_connection_cannot_clear_its_replacement() {
        let folder = tempfile::tempdir().unwrap();
        let client = RemoteClient::new(folder.path().to_string_lossy().into()).unwrap();
        let first = client.begin_speech().unwrap();
        assert!(client.begin_speech().is_err());
        client.cancel();
        let second = client.begin_speech().unwrap();
        assert!(!client.end_speech(&first));
        assert!(client.end_speech(&second));
    }

    #[test]
    fn a_cancel_while_the_phone_still_connects_stops_the_dictation() {
        let folder = tempfile::tempdir().unwrap();
        let client = RemoteClient::new(folder.path().to_string_lossy().into_owned()).unwrap();
        let computer = TestComputer::open();
        lock(&client.saved).push(Saved {
            name: "Desk".into(),
            address: format!("127.0.0.1:{}", computer.port),
            key: computer.identity.public(),
        });
        let id = client.desktops()[0].id.clone();
        let wav = folder.path().join("a.wav");
        std::fs::write(&wav, b"RIFF").unwrap();
        let model = catalog::embedded().whisper[0].id.clone();
        let dictation = {
            let client = Arc::clone(&client);
            let wav = wav.to_string_lossy().into_owned();
            std::thread::spawn(move || client.transcribe(id, wav, model, None, None))
        };
        // The computer has not answered yet, so the phone still waits for the handshake.
        std::thread::sleep(Duration::from_millis(300));
        client.cancel();
        let peer = computer.accept(vec![client.identity.public()], None);
        let problem = dictation.join().unwrap().unwrap_err();
        assert!(problem.to_string().contains("cancelled"), "{problem}");
        assert!(lock(&client.speech).is_none());
        drop(peer);
    }

    /// Ends the connection of the computer when it is dropped.
    type Silent = (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>);

    /// Saves a computer that lets the phone in and never answers the load.
    fn silent_computer(client: &RemoteClient) -> (String, Silent) {
        let computer = TestComputer::open();
        lock(&client.saved).push(Saved {
            name: "Desk".into(),
            address: format!("127.0.0.1:{}", computer.port),
            key: computer.identity.public(),
        });
        let id = client.desktops()[0].id.clone();
        let listener = computer.listener();
        let identity = Identity::from_private(computer.identity.private()).unwrap();
        let pins = vec![client.identity.public()];
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let peer = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            let limit = Duration::from_secs(3);
            let session = RemoteStream::accept(socket, &identity, &pins, None, limit);
            let _ = wait.recv();
            drop(session);
        });
        (id, (release, peer))
    }

    fn options() -> CleanupOptions {
        CleanupOptions {
            rules: true,
            spoken_punctuation: false,
            profile: "general".into(),
            selected_text: false,
            language: String::new(),
        }
    }

    #[test]
    fn a_computer_that_never_answers_is_a_timeout_and_not_a_missing_model() {
        let folder = tempfile::tempdir().unwrap();
        let client = RemoteClient::new(folder.path().to_string_lossy().into_owned()).unwrap();
        let (id, (release, peer)) = silent_computer(&client);
        let done = client.cleanup(id, "hello there".into(), options(), String::new());
        assert_eq!(done.unwrap().outcome, "timeout");
        drop(release);
        peer.join().unwrap();
    }

    #[test]
    fn a_cancelled_cleanup_does_not_wait_for_the_model_of_the_computer() {
        let folder = tempfile::tempdir().unwrap();
        let client = RemoteClient::new(folder.path().to_string_lossy().into_owned()).unwrap();
        let (id, (release, peer)) = silent_computer(&client);
        let running = Arc::clone(&client);
        let cleanup = std::thread::spawn(move || {
            running.cleanup(id, "hello there".into(), options(), String::new())
        });
        std::thread::sleep(Duration::from_secs(1));
        assert!(!cleanup.is_finished(), "it waits for the model");
        let asked = Instant::now();
        client.cancel_cleanup();
        assert_eq!(cleanup.join().unwrap().unwrap().outcome, "timeout");
        assert!(
            asked.elapsed() < Duration::from_secs(5),
            "{:?}",
            asked.elapsed()
        );
        drop(release);
        peer.join().unwrap();
    }

    #[test]
    fn it_pairs_by_code_and_by_qr_then_reaches_only_the_saved_computer() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().to_string_lossy().into_owned();
        let client = RemoteClient::new(data.clone()).unwrap();
        assert!(client.desktops().is_empty());
        assert!(
            client
                .pair_code("1234".into(), "127.0.0.1".into(), String::new())
                .is_err()
        );
        assert!(
            client
                .pair_code("12345678".into(), " ".into(), String::new())
                .is_err()
        );

        let computer = TestComputer::open();
        let offer = computer.offer();
        let code = offer.code().to_owned();
        let peer = computer.accept(Vec::new(), Some(offer));
        let desktop = client
            .pair_code(
                format!("{} {}", &code[..4], &code[4..]),
                format!("127.0.0.1:{}", computer.port),
                String::new(),
            )
            .unwrap();
        let phone = peer.join().unwrap().unwrap();
        assert_eq!(phone, client.identity.public());
        assert_eq!(desktop.name, "Studio Mac");
        assert_eq!(desktop.id, hex(&computer.identity.public()));

        let offer = computer.offer();
        let payload = offer.qr_payload();
        let peer = computer.accept(Vec::new(), Some(offer));
        let again = client.pair_qr(payload, "Desk".into()).unwrap();
        peer.join().unwrap().unwrap();
        assert_eq!(
            (again.id.as_str(), again.name.as_str()),
            (desktop.id.as_str(), "Desk")
        );
        assert_eq!(client.desktops().len(), 1);

        let peer = computer.accept(vec![phone], None);
        client.ping(desktop.id.clone()).unwrap();
        assert_eq!(peer.join().unwrap(), Some(phone));

        client
            .rename(desktop.id.clone(), " Studio ".into())
            .unwrap();
        let reopened = RemoteClient::new(data).unwrap();
        assert_eq!(reopened.identity.public(), phone);
        assert_eq!(
            reopened.desktops(),
            [RemoteDesktop {
                id: desktop.id.clone(),
                name: "Studio".into(),
                address: format!("127.0.0.1:{}", computer.port),
            }]
        );
        reopened.forget(desktop.id.clone()).unwrap();
        assert!(reopened.desktops().is_empty());
        assert!(reopened.ping(desktop.id).is_err());
    }

    #[test]
    fn addresses_get_the_default_port_and_models_match_the_job() {
        assert_eq!(address_of("192.168.1.20").unwrap(), "192.168.1.20:47321");
        assert_eq!(address_of(" mac.local:5000 ").unwrap(), "mac.local:5000");
        assert_eq!(address_of("fe80::1").unwrap(), "[fe80::1]:47321");
        assert_eq!(address_of("fd00::1:20").unwrap(), "[fd00::1:20]:47321");
        assert_eq!(address_of("[fd00::1:20]").unwrap(), "[fd00::1:20]:47321");
        assert_eq!(address_of("[fd00::1]:5000").unwrap(), "[fd00::1]:5000");
        assert!(address_of("two words").is_err());
        assert_eq!(model(false).unwrap().1, PromptFamily::S1Mini);
        assert_eq!(model(true).unwrap().1, PromptFamily::Qwen35);
        assert_eq!(unhex(&hex(&[7; 32])), Some([7; 32]));
        assert_eq!(unhex("zz"), None);
    }
}
