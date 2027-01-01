use crate::cancels::{Cancels, Watch};
use crate::clean_pieces::{clean_parts, clean_pieces};
use crate::system_llm::{check_edit, edit_max_tokens, edited, result, tuned};
use crate::{CleanupOptions, CleanupParts, CleanupResult, MobileError, Transcript};
use hushpen_core::cleanup::{guard, outcome::Outcome};
use hushpen_core::endpoint::{self, Target};
use hushpen_core::llm_prompt::{self, COMMAND_SYSTEM, cleanup_prompt};
use hushpen_store::net::client::{Answer, Client, Failure};
use serde_json::Value;
use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

static CANCELS: Cancels = Cancels::new();

const TEST_TIMEOUT: Duration = Duration::from_secs(10);
const CHAT_TIMEOUT: Duration = Duration::from_secs(20);
const SPEECH_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_REPLY_BYTES: u64 = 256 * 1024;
const MAX_MODELS_BYTES: u64 = 8 * 1024 * 1024;
const MAX_AUDIO_BYTES: u64 = 25 * 1024 * 1024;
const BOUNDARY: &str = "hushpen-7d1c3f5a9b2e4c6f8a0b";

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct OnlineEndpoint {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

struct Call {
    target: Target,
    client: Client,
    key: Option<String>,
}

fn open(endpoint: &OnlineEndpoint, timeout: Duration) -> Result<Call, MobileError> {
    let target = endpoint::check_url(&endpoint.base_url).map_err(|problem| {
        MobileError::invalid(problem.reason().replace("this computer", "this device"))
    })?;
    let key = endpoint.api_key.trim();
    if !key.is_empty() && !endpoint::key_is_valid(key) {
        return Err(MobileError::invalid("The API key is not valid."));
    }
    Ok(Call {
        client: Client::endpoint(target.secure, timeout),
        target,
        key: Some(key.to_owned()).filter(|key| !key.is_empty()),
    })
}

fn text(answer: Result<Answer, Failure>) -> Result<String, MobileError> {
    let answer = answer.map_err(|failure| {
        MobileError::failed(match failure {
            Failure::Timeout => "The endpoint did not answer in time.",
            _ => "The endpoint could not be reached.",
        })
    })?;
    status(answer.status)?;
    Ok(String::from_utf8_lossy(&answer.body).into_owned())
}

fn status(code: u16) -> Result<(), MobileError> {
    match code {
        200..300 => Ok(()),
        401 | 403 => Err(MobileError::failed("The endpoint refused the API key.")),
        404 => Err(MobileError::failed(
            "The endpoint does not have this address. Check the base URL.",
        )),
        code => Err(MobileError::failed(format!(
            "The endpoint answered with HTTP {code}."
        ))),
    }
}

impl Call {
    fn get(&self, url: &str, limit: u64) -> Result<String, MobileError> {
        text(self.client.get(url, &[], self.key.as_deref(), limit))
    }

    fn post(&self, url: &str, kind: &str, body: Vec<u8>) -> Result<String, MobileError> {
        text(
            self.client
                .post(url, kind, self.key.as_deref(), body, MAX_REPLY_BYTES),
        )
    }

    fn chat(
        &self,
        model: &str,
        system: &str,
        user: &str,
        tokens: u32,
    ) -> Result<String, MobileError> {
        if model.trim().is_empty() {
            return Err(MobileError::invalid("Enter the name of the model."));
        }
        let body = endpoint::chat_body(model.trim(), system, user, tokens);
        let reply = self.post(
            &self.target.chat_url(),
            "application/json",
            body.into_bytes(),
        )?;
        endpoint::reply_text(&reply)
            .ok_or_else(|| MobileError::failed("The endpoint did not send a chat completion."))
    }
}

fn model_ids(body: &str) -> Result<Vec<String>, MobileError> {
    let invalid = || MobileError::failed("The endpoint did not send a model list.");
    let value: Value = serde_json::from_str(body).map_err(|_| invalid())?;
    let models = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    models
        .iter()
        .map(|model| {
            model
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(invalid)
        })
        .collect()
}

#[uniffi::export]
pub fn online_models(endpoint: OnlineEndpoint) -> Result<Vec<String>, MobileError> {
    let call = open(&endpoint, TEST_TIMEOUT)?;
    model_ids(&call.get(&call.target.models_url(), MAX_MODELS_BYTES)?)
}

#[uniffi::export]
pub fn online_cleanup(
    endpoint: OnlineEndpoint,
    raw: String,
    options: CleanupOptions,
    prompt: String,
    keep: Vec<String>,
) -> Result<CleanupResult, MobileError> {
    cleanup(endpoint, raw, options, prompt, keep, CANCELS.watch(), None)
}

/// Cleans selected text part by part, as [`crate::SystemCleanup::clean_parts`] does. It fails with
/// what is wrong with the endpoint when that kept all parts as they were.
#[uniffi::export]
pub fn online_cleanup_parts(
    endpoint: OnlineEndpoint,
    raw: String,
    options: CleanupOptions,
    prompt: String,
    keep: Vec<String>,
    parts: Arc<dyn CleanupParts>,
) -> Result<CleanupResult, MobileError> {
    let watch = CANCELS.watch();
    cleanup(endpoint, raw, options, prompt, keep, watch, Some(parts))
}

/// Ends the online cleanup that runs now, with the outcome `timeout`.
#[uniffi::export]
pub fn cancel_online_cleanup() {
    CANCELS.cancel();
}

fn cleanup(
    endpoint: OnlineEndpoint,
    raw: String,
    options: CleanupOptions,
    prompt: String,
    keep: Vec<String>,
    watch: Watch<'_>,
    parts: Option<Arc<dyn CleanupParts>>,
) -> Result<CleanupResult, MobileError> {
    let tuned = tuned(&options, prompt)?;
    let system = cleanup_prompt(llm_prompt::Target::Endpoint, &tuned, &keep).system();
    // All pieces share one connection.
    let call = open(&endpoint, CHAT_TIMEOUT).map(Arc::new);
    // A person who waits for selected text can read what is wrong. A dictation keeps its text.
    let call = if parts.is_some() {
        Some(call?)
    } else {
        call.ok()
    };
    let mut problem = None;
    let model = |piece: &str| {
        let rule = piece.to_owned();
        let Some(call) = call.clone() else {
            return Ok(result(rule, Outcome::Unavailable));
        };
        let tokens =
            u32::try_from((rule.chars().count() * 3 / 2 + 40).clamp(64, 2048) / 2).unwrap_or(1024);
        let (model, system) = (endpoint.model.clone(), system.clone());
        let user = endpoint::transcript_user(&rule);
        let reply = cancellable(watch, move || {
            call.chat(&model, &system, &user, tokens.max(32))
        });
        let Some(reply) = reply else {
            return Ok(result(rule, Outcome::Timeout));
        };
        let keep = hushpen_core::dictionary::keep_in(&rule, &keep);
        Ok(match reply {
            Ok(output) => match guard::check_keeping(&rule, &output, &keep) {
                Ok(text) => result(text, Outcome::Used),
                Err(_) => result(rule, Outcome::GuardRejected),
            },
            Err(MobileError::Failed { detail }) if detail.contains("in time") => {
                result(rule, Outcome::Timeout)
            }
            Err(error) => {
                problem.get_or_insert(error);
                result(rule, Outcome::Error)
            }
        })
    };
    let Some(parts) = parts else {
        return clean_pieces(&raw, &options, model);
    };
    let done = clean_parts(&raw, model, || watch.cancelled(), parts.as_ref())?;
    match problem {
        Some(problem) if done.outcome == Outcome::Error.key() => Err(problem),
        _ => Ok(done),
    }
}

/// Runs `call` on a thread of its own, because nothing can stop a request that waits for its
/// answer. `None` after a cancel; the request then ends by itself at its time limit.
fn cancellable(
    watch: Watch<'_>,
    call: impl FnOnce() -> Result<String, MobileError> + Send + 'static,
) -> Option<Result<String, MobileError>> {
    if watch.cancelled() {
        return None;
    }
    let (sender, receiver) = mpsc::channel();
    let started = std::thread::Builder::new()
        .name("hushpen-online-cleanup".into())
        .spawn(move || sender.send(call()));
    if let Err(problem) = started {
        return Some(Err(MobileError::failed(problem)));
    }
    watch.wait(CHAT_TIMEOUT * 2, |time| match receiver.recv_timeout(time) {
        Ok(reply) => Some(reply),
        Err(RecvTimeoutError::Timeout) => None,
        Err(RecvTimeoutError::Disconnected) => {
            Some(Err(MobileError::failed("The request ended early.")))
        }
    })
}

#[uniffi::export]
pub fn online_rewrite(
    endpoint: OnlineEndpoint,
    text: String,
    instruction: String,
) -> Result<CleanupResult, MobileError> {
    rewrite(endpoint, text, instruction, CANCELS.watch())
}

fn rewrite(
    endpoint: OnlineEndpoint,
    text: String,
    instruction: String,
    watch: Watch<'_>,
) -> Result<CleanupResult, MobileError> {
    check_edit(&text, &instruction)?;
    let user = llm_prompt::command_user(&instruction, &text);
    let tokens = edit_max_tokens(&text);
    match cancellable(watch, move || {
        open(&endpoint, CHAT_TIMEOUT)?.chat(&endpoint.model, COMMAND_SYSTEM, &user, tokens)
    }) {
        Some(output) => Ok(edited(text, &output?)),
        None => Ok(result(text, Outcome::Timeout)),
    }
}

fn field(body: &mut Vec<u8>, name: &str, value: &str) {
    body.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        )
        .as_bytes(),
    );
}

fn plain(value: &str) -> String {
    value.chars().filter(|c| !c.is_control()).collect()
}

fn speech_body(model: &str, language: Option<&str>, prompt: Option<&str>, audio: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(audio.len() + 1024);
    field(&mut body, "model", &plain(model));
    field(&mut body, "response_format", "json");
    if let Some(language) = language.filter(|code| !code.is_empty() && *code != "auto") {
        field(&mut body, "language", &plain(language));
    }
    if let Some(prompt) = prompt.filter(|prompt| !prompt.trim().is_empty()) {
        field(&mut body, "prompt", &plain(prompt));
    }
    body.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(audio);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    body
}

// Use complete sample frames. Extra RIFF chunks and their padding are not audio.
fn recording_ms(audio: &[u8]) -> Result<u64, MobileError> {
    if !audio.starts_with(b"RIFF") {
        // Preserve the phone recorder estimate for uploads without a WAV header.
        return Ok(audio.len().saturating_sub(44) as u64 / 32);
    }
    let invalid = || MobileError::invalid("The recording has an invalid WAV header.");
    let mut chunks = audio
        .get(8..)
        .and_then(|bytes| bytes.strip_prefix(b"WAVE"))
        .ok_or_else(invalid)?;
    let mut format = None;
    while let Some((header, rest)) = chunks.split_at_checked(8) {
        let size = u32::from_le_bytes(header[4..].try_into().map_err(|_| invalid())?) as usize;
        // A growing phone recording still has the empty header until it is closed.
        if &header[..4] == b"data" {
            let (rate, frame) = format.ok_or_else(invalid)?;
            let bytes = match size {
                0 | 0xffff_ffff => rest.len(),
                n if n <= rest.len() => n,
                _ => return Err(invalid()),
            };
            let frames = bytes as u64 / u64::from(frame);
            return Ok(frames * 1000 / u64::from(rate));
        }
        let (chunk, next) = rest.split_at_checked(size).ok_or_else(invalid)?;
        if &header[..4] == b"fmt " {
            let fmt = chunk.first_chunk::<16>().ok_or_else(invalid)?;
            let rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            let frame = u16::from_le_bytes([fmt[12], fmt[13]]);
            if rate == 0 || frame == 0 {
                return Err(invalid());
            }
            format = Some((rate, frame));
        }
        chunks = next.get(size % 2..).ok_or_else(invalid)?;
    }
    Err(invalid())
}

#[uniffi::export]
pub fn online_transcribe(
    endpoint: OnlineEndpoint,
    wav_path: String,
    language: Option<String>,
    prompt: Option<String>,
) -> Result<Transcript, MobileError> {
    if endpoint.model.trim().is_empty() {
        return Err(MobileError::invalid("Enter the name of the speech model."));
    }
    let call = open(&endpoint, SPEECH_TIMEOUT)?;
    let file = std::fs::File::open(wav_path).map_err(MobileError::failed)?;
    let metadata = file.metadata().map_err(MobileError::failed)?;
    if !metadata.is_file() {
        return Err(MobileError::invalid("The recording must be a file."));
    }
    let too_long =
        || MobileError::invalid("The recording is too long for an online model (25 MB at most).");
    if metadata.len() > MAX_AUDIO_BYTES {
        return Err(too_long());
    }
    let mut audio = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_AUDIO_BYTES + 1)
        .read_to_end(&mut audio)
        .map_err(MobileError::failed)?;
    if audio.len() as u64 > MAX_AUDIO_BYTES {
        return Err(too_long());
    }
    let audio_ms = recording_ms(&audio)?;
    let body = speech_body(
        endpoint.model.trim(),
        language.as_deref(),
        prompt.as_deref(),
        &audio,
    );
    let reply = call.post(
        &format!("{}/audio/transcriptions", call.target.base),
        &format!("multipart/form-data; boundary={BOUNDARY}"),
        body,
    )?;
    let value: Value = serde_json::from_str(&reply)
        .map_err(|_| MobileError::failed("The endpoint did not send a transcript."))?;
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| MobileError::failed("The endpoint did not send a transcript."))?;
    Ok(Transcript {
        text: text.trim().to_owned(),
        language: value
            .get("language")
            .and_then(Value::as_str)
            .or(language.as_deref())
            .unwrap_or_default()
            .to_owned(),
        audio_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_store::net::test_server::{Req, TestServer, respond, respond_open};

    const OUTSIDE: &str = "example.com";

    fn serve(code: u16, reply: String) -> TestServer {
        TestServer::start(move |_, stream| {
            respond(stream, &format!("{code} X"), &[], reply.as_bytes());
        })
    }

    fn at(server: &TestServer, model: &str) -> OnlineEndpoint {
        endpoint(&server.url("/v1"), model)
    }

    /// The one request the server got.
    fn request(server: &TestServer) -> Req {
        let mut seen = server.seen();
        assert_eq!(seen.len(), 1);
        seen.remove(0)
    }

    fn endpoint(url: &str, model: &str) -> OnlineEndpoint {
        OnlineEndpoint {
            base_url: url.into(),
            api_key: "sk-test".into(),
            model: model.into(),
        }
    }

    fn chat(text: &str) -> String {
        serde_json::json!({"choices":[{"message":{"role":"assistant","content":text}}]}).to_string()
    }

    fn options() -> CleanupOptions {
        CleanupOptions {
            rules: true,
            spoken_punctuation: true,
            profile: "general".into(),
            selected_text: false,
            language: String::new(),
        }
    }

    #[test]
    fn the_test_lists_models_with_the_key_and_names_what_failed() {
        let server = serve(
            200,
            r#"{"data":[{"id":"gpt-a"},{"id":"whisper-1"}]}"#.into(),
        );
        assert_eq!(
            online_models(at(&server, "")).unwrap(),
            ["gpt-a", "whisper-1"]
        );
        let seen = request(&server);
        assert_eq!(
            (seen.method.as_str(), seen.path.as_str()),
            ("GET", "/v1/models")
        );
        assert_eq!(seen.header("authorization"), Some("Bearer sk-test"));
        let server = serve(401, "{}".into());
        assert_eq!(
            online_models(at(&server, "")).unwrap_err().to_string(),
            "The endpoint refused the API key."
        );
        for (url, message) in [
            (String::new(), "Enter the address of the API service."),
            (
                format!("http://{OUTSIDE}/v1"),
                "Use https. Plain http works only for this device.",
            ),
            (
                "ftp://x".into(),
                "The address is not a valid http or https URL.",
            ),
        ] {
            assert_eq!(
                online_models(endpoint(&url, "")).unwrap_err().to_string(),
                message
            );
        }
        let mut bad = endpoint(&format!("https://{OUTSIDE}/v1"), "");
        bad.api_key = "two words".into();
        assert_eq!(
            online_models(bad).unwrap_err().to_string(),
            "The API key is not valid."
        );
    }

    #[test]
    fn cleanup_sends_the_prompt_and_keeps_rule_text_on_any_failure() {
        let server = serve(200, chat("<transcript>Hello there, Zorvath!</transcript>"));
        let cleaned = online_cleanup(
            at(&server, "gpt-a"),
            "um hello there zorvath".into(),
            options(),
            "Make it cheerful.".into(),
            vec!["Zorvath".into()],
        )
        .unwrap();
        assert_eq!(
            (cleaned.text.as_str(), cleaned.outcome.as_str()),
            ("Hello there, Zorvath!", "used")
        );
        let seen = request(&server);
        assert_eq!(
            (seen.method.as_str(), seen.path.as_str()),
            ("POST", "/v1/chat/completions")
        );
        assert!(
            seen.body
                .contains("Make it cheerful. These words are spelled on purpose")
        );
        assert!(
            seen.body
                .contains("<transcript>Hello there zorvath.</transcript>")
        );
        for (code, reply, outcome) in [
            (500, "{}".to_owned(), "error"),
            (200, chat("I cannot help with that."), "guard_rejected"),
            (200, "not json".to_owned(), "error"),
        ] {
            let server = serve(code, reply);
            let kept = online_cleanup(
                at(&server, "gpt-a"),
                "um hello there".into(),
                options(),
                String::new(),
                Vec::new(),
            )
            .unwrap();
            assert_eq!(
                (kept.text.as_str(), kept.outcome.as_str()),
                ("Hello there.", outcome)
            );
        }
        let off = online_cleanup(
            endpoint("", "gpt-a"),
            "um hi".into(),
            options(),
            String::new(),
            Vec::new(),
        );
        assert_eq!(off.unwrap().outcome, "unavailable");
    }

    #[test]
    fn selected_text_says_what_is_wrong_with_the_endpoint() {
        struct Quiet;
        impl CleanupParts for Quiet {
            fn begin(&self, _: u32) {}
            fn done(&self, _: crate::CleanupPart) {}
        }
        let problem = |endpoint| {
            online_cleanup_parts(
                endpoint,
                "um hello there".into(),
                options(),
                String::new(),
                Vec::new(),
                Arc::new(Quiet),
            )
            .unwrap_err()
            .to_string()
        };
        let refused = serve(401, "{}".to_owned());
        assert!(problem(at(&refused, "gpt-a")).contains("refused the API key"));
        let wrong = serve(200, "not json".to_owned());
        assert!(problem(at(&wrong, "gpt-a")).contains("chat completion"));
        let nowhere = problem(endpoint("", "gpt-a"));
        assert!(!nowhere.is_empty(), "{nowhere}");
    }

    #[test]
    fn the_pieces_of_a_text_share_one_connection_and_a_cancel_ends_them() {
        // Each sentence differs, so the guard takes the same text back.
        let raw: String = (100..350)
            .map(|room| format!("We meet in room {room}. "))
            .collect();
        let selected = || CleanupOptions {
            selected_text: true,
            ..options()
        };
        let server = TestServer::keep_alive(|request, stream| {
            let sent = request.body.split("<transcript>").last().unwrap();
            let text = sent.split("</transcript>").next().unwrap();
            respond_open(stream, "200 OK", &[], chat(text).as_bytes());
        });
        let cancels = Cancels::new();
        let run = |server: &TestServer, watch| {
            let endpoint = at(server, "gpt-a");
            cleanup(
                endpoint,
                raw.clone(),
                selected(),
                String::new(),
                Vec::new(),
                watch,
                None,
            )
            .unwrap()
        };
        assert_eq!(run(&server, cancels.watch()).outcome, "used");
        assert!(server.seen().len() > 2);
        assert_eq!(server.connections(), 1);

        let slow = TestServer::start(|_, _| std::thread::sleep(Duration::from_secs(5)));
        let watch = cancels.watch();
        let began = std::time::Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(300));
                cancels.cancel();
            });
            let done = run(&slow, watch);
            assert_eq!((done.text, done.outcome), (raw.clone(), "timeout".into()));
        });
        assert!(began.elapsed() < Duration::from_secs(3));
        assert_eq!(slow.seen().len(), 1);
    }

    #[test]
    fn a_stop_ends_the_wait_for_an_online_edit() {
        let cancels = Arc::new(Cancels::new());
        let stop = Arc::clone(&cancels);
        let server = TestServer::start(move |_, _| {
            stop.cancel();
            std::thread::sleep(Duration::from_secs(2));
        });
        let began = std::time::Instant::now();
        let done = rewrite(
            at(&server, "gpt-a"),
            "hello".into(),
            "shorter".into(),
            cancels.watch(),
        )
        .unwrap();
        assert_eq!(done.outcome, "timeout");
        assert_eq!(done.text, "hello");
        assert!(began.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn rewrite_uses_the_command_prompt() {
        let server = serve(200, chat("Dear team, the report is ready."));
        let done = online_rewrite(
            at(&server, "gpt-a"),
            "hey the report is ready".into(),
            "make it formal".into(),
        )
        .unwrap();
        assert_eq!(done.text, "Dear team, the report is ready.");
        let seen = request(&server);
        assert!(seen.body.contains("You edit text."));
        assert!(seen.body.contains("Instruction: make it formal"));
        assert!(online_rewrite(at(&server, ""), "text".into(), "shorter".into()).is_err());
    }

    #[test]
    fn an_invalid_model_list_is_not_a_successful_connection_test() {
        assert!(model_ids(r#"{"data":[]}"#).unwrap().is_empty());
        for reply in ["not json", "{}", r#"{"data":[{"id":null}]}"#] {
            assert!(model_ids(reply).is_err());
        }
    }

    #[test]
    fn duration_counts_stereo_frames_and_skips_padded_chunks() {
        let mut wav = b"RIFF\0\0\0\0WAVEJUNK\x01\0\0\0x\0fmt \x10\0\0\0\x01\0\x02\0".to_vec();
        let rate = wav.len();
        wav.extend(48_000u32.to_le_bytes());
        wav.extend(192_000u32.to_le_bytes());
        wav.extend(b"\x04\0\x10\0data");
        let size = wav.len();
        wav.extend(192_000u32.to_le_bytes());
        wav.resize(wav.len() + 192_000, 0);
        assert_eq!(recording_ms(&wav).unwrap(), 1000);
        wav[size..size + 4].fill(0);
        assert_eq!(recording_ms(&wav).unwrap(), 1000);
        assert!(recording_ms(&wav[..rate + 1]).is_err());
        wav[rate + 8] = 0;
        assert!(recording_ms(&wav).is_err());
        wav[rate + 8] = 4;
        wav[rate..rate + 4].fill(0);
        assert!(recording_ms(&wav).is_err());
    }

    #[test]
    fn speech_posts_the_recording_as_a_form() {
        let folder = tempfile::tempdir().unwrap();
        let wav = folder.path().join("a.wav");
        std::fs::write(&wav, vec![7u8; 44 + 32_000]).unwrap();
        let server = serve(200, r#"{"text":" hello world ","language":"en"}"#.into());
        let transcript = online_transcribe(
            at(&server, "whisper-1"),
            wav.to_str().unwrap().into(),
            Some("en".into()),
            Some("Zorvath\r\ninjected".into()),
        )
        .unwrap();
        assert_eq!(
            (
                transcript.text.as_str(),
                transcript.language.as_str(),
                transcript.audio_ms
            ),
            ("hello world", "en", 1_000)
        );
        let seen = request(&server);
        assert_eq!(
            (seen.method.as_str(), seen.path.as_str()),
            ("POST", "/v1/audio/transcriptions")
        );
        for part in [
            "name=\"model\"\r\n\r\nwhisper-1\r\n",
            "name=\"language\"\r\n\r\nen\r\n",
            "name=\"prompt\"\r\n\r\nZorvathinjected\r\n",
            "filename=\"audio.wav\"",
        ] {
            assert!(seen.body.contains(part), "{part}");
        }
        assert!(
            online_transcribe(at(&server, ""), wav.to_str().unwrap().into(), None, None).is_err()
        );
    }
}
