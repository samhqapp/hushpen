use crate::system_llm::{check_edit, edit_max_tokens, edited, result, tuned};
use crate::{CleanupOptions, CleanupResult, MobileError, Transcript};
use hushpen_core::cleanup::{guard, outcome::Outcome};
use hushpen_core::endpoint::{self, Target};
use hushpen_core::llm_prompt::{self, COMMAND_SYSTEM, cleanup_prompt};
use serde_json::Value;
use std::time::Duration;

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
    agent: ureq::Agent,
    key: Option<String>,
}

fn open(endpoint: &OnlineEndpoint, timeout: Duration) -> Result<Call, MobileError> {
    let target = endpoint::check_url(&endpoint.base_url).map_err(|problem| {
        MobileError::invalid(problem.reason().replace("this computer", "this phone"))
    })?;
    let key = endpoint.api_key.trim();
    if !key.is_empty() && !endpoint::key_is_valid(key) {
        return Err(MobileError::invalid("The API key is not valid."));
    }
    let config = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .https_only(target.secure)
        .proxy(None)
        .timeout_global(Some(timeout))
        .user_agent(format!("Hushpen/{}", hushpen_core::BUILD_VERSION))
        .build();
    Ok(Call {
        target,
        agent: ureq::Agent::new_with_config(config),
        key: Some(key.to_owned()).filter(|key| !key.is_empty()),
    })
}

fn problem(error: &ureq::Error) -> MobileError {
    MobileError::failed(match error {
        ureq::Error::Timeout(_) => "The endpoint did not answer in time.",
        _ => "The endpoint could not be reached.",
    })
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
    fn get(&self, url: String, limit: u64) -> Result<String, MobileError> {
        let mut request = self.agent.get(url);
        if let Some(key) = &self.key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        let mut response = request.call().map_err(|error| problem(&error))?;
        status(response.status().as_u16())?;
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_string()
            .map_err(|error| problem(&error))
    }

    fn post(&self, url: String, kind: &str, body: Vec<u8>) -> Result<String, MobileError> {
        let mut request = self.agent.post(url).header("Content-Type", kind);
        if let Some(key) = &self.key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        let mut response = request.send(body).map_err(|error| problem(&error))?;
        status(response.status().as_u16())?;
        response
            .body_mut()
            .with_config()
            .limit(MAX_REPLY_BYTES)
            .read_to_string()
            .map_err(|error| problem(&error))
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
            self.target.chat_url(),
            "application/json",
            body.into_bytes(),
        )?;
        endpoint::reply_text(&reply)
            .ok_or_else(|| MobileError::failed("The endpoint did not send a chat completion."))
    }
}

fn model_ids(body: &str) -> Vec<String> {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            Some(
                value
                    .get("data")?
                    .as_array()?
                    .iter()
                    .filter_map(|model| model.get("id")?.as_str().map(str::to_owned))
                    .collect(),
            )
        })
        .unwrap_or_default()
}

#[uniffi::export]
pub fn online_models(endpoint: OnlineEndpoint) -> Result<Vec<String>, MobileError> {
    let call = open(&endpoint, TEST_TIMEOUT)?;
    Ok(model_ids(
        &call.get(call.target.models_url(), MAX_MODELS_BYTES)?,
    ))
}

#[uniffi::export]
pub fn online_cleanup(
    endpoint: OnlineEndpoint,
    raw: String,
    options: CleanupOptions,
    prompt: String,
    keep: Vec<String>,
) -> Result<CleanupResult, MobileError> {
    let tuned = tuned(&options, prompt)?;
    let rule = options.rule_text(&raw)?;
    if rule.is_empty() {
        return Ok(result(rule, Outcome::Off));
    }
    let Ok(call) = open(&endpoint, CHAT_TIMEOUT) else {
        return Ok(result(rule, Outcome::Unavailable));
    };
    let system = cleanup_prompt(llm_prompt::Target::Endpoint, &tuned, &keep).system();
    let tokens =
        u32::try_from((rule.chars().count() * 3 / 2 + 40).clamp(64, 2048) / 2).unwrap_or(1024);
    let reply = call.chat(
        &endpoint.model,
        &system,
        &endpoint::transcript_user(&rule),
        tokens.max(32),
    );
    Ok(match reply {
        Ok(output) => match guard::check_keeping(&rule, &output, &keep) {
            Ok(text) => result(text, Outcome::Used),
            Err(_) => result(rule, Outcome::GuardRejected),
        },
        Err(MobileError::Failed { detail }) if detail.contains("in time") => {
            result(rule, Outcome::Timeout)
        }
        Err(_) => result(rule, Outcome::Error),
    })
}

#[uniffi::export]
pub fn online_rewrite(
    endpoint: OnlineEndpoint,
    text: String,
    instruction: String,
) -> Result<CleanupResult, MobileError> {
    check_edit(&text, &instruction)?;
    let output = open(&endpoint, CHAT_TIMEOUT)?.chat(
        &endpoint.model,
        COMMAND_SYSTEM,
        &llm_prompt::command_user(&instruction, &text),
        edit_max_tokens(&text),
    )?;
    Ok(edited(text, &output))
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
    let size = std::fs::metadata(&wav_path)
        .map_err(MobileError::failed)?
        .len();
    if size > MAX_AUDIO_BYTES {
        return Err(MobileError::invalid(
            "The recording is too long for an online model (25 MB at most).",
        ));
    }
    let audio = std::fs::read(&wav_path).map_err(MobileError::failed)?;
    let body = speech_body(
        endpoint.model.trim(),
        language.as_deref(),
        prompt.as_deref(),
        &audio,
    );
    let reply = call.post(
        format!("{}/audio/transcriptions", call.target.base),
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
        audio_ms: audio.len().saturating_sub(44) as u64 / 32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    fn serve(code: u16, reply: String) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let count = socket.read(&mut buffer).unwrap();
                seen.extend_from_slice(&buffer[..count]);
                let text = String::from_utf8_lossy(&seen).into_owned();
                let Some(head) = text.find("\r\n\r\n") else {
                    continue;
                };
                let length = text
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or(0);
                if count == 0 || seen.len() >= head + 4 + length {
                    break;
                }
            }
            write!(
                socket,
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
            let _ = sender.send(String::from_utf8_lossy(&seen).into_owned());
        });
        (url, receiver)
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
        }
    }

    #[test]
    fn the_test_lists_models_with_the_key_and_names_what_failed() {
        let (url, seen) = serve(
            200,
            r#"{"data":[{"id":"gpt-a"},{"id":"whisper-1"}]}"#.into(),
        );
        assert_eq!(
            online_models(endpoint(&url, "")).unwrap(),
            ["gpt-a", "whisper-1"]
        );
        let request = seen.recv().unwrap();
        assert!(request.starts_with("GET /v1/models "));
        assert!(
            request
                .to_lowercase()
                .contains("authorization: bearer sk-test")
        );
        let (url, _) = serve(401, "{}".into());
        assert_eq!(
            online_models(endpoint(&url, "")).unwrap_err().to_string(),
            "The endpoint refused the API key."
        );
        for (url, message) in [
            ("", "Enter the address of the endpoint."),
            (
                "http://example.com/v1",
                "Use https. Plain http works only for this phone.",
            ),
            ("ftp://x", "The address is not a valid http or https URL."),
        ] {
            assert_eq!(
                online_models(endpoint(url, "")).unwrap_err().to_string(),
                message
            );
        }
        let mut bad = endpoint("https://example.com/v1", "");
        bad.api_key = "two words".into();
        assert_eq!(
            online_models(bad).unwrap_err().to_string(),
            "The API key is not valid."
        );
    }

    #[test]
    fn cleanup_sends_the_prompt_and_keeps_rule_text_on_any_failure() {
        let (url, seen) = serve(200, chat("<transcript>Hello there, Zorvath!</transcript>"));
        let cleaned = online_cleanup(
            endpoint(&url, "gpt-a"),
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
        let request = seen.recv().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions "));
        assert!(request.contains("Make it cheerful. These words are spelled on purpose"));
        assert!(request.contains("<transcript>Hello there zorvath.</transcript>"));
        for (code, reply, outcome) in [
            (500, "{}".to_owned(), "error"),
            (200, chat("I cannot help with that."), "guard_rejected"),
            (200, "not json".to_owned(), "error"),
        ] {
            let (url, _) = serve(code, reply);
            let kept = online_cleanup(
                endpoint(&url, "gpt-a"),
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
    fn rewrite_uses_the_command_prompt() {
        let (url, seen) = serve(200, chat("Dear team, the report is ready."));
        let done = online_rewrite(
            endpoint(&url, "gpt-a"),
            "hey the report is ready".into(),
            "make it formal".into(),
        )
        .unwrap();
        assert_eq!(done.text, "Dear team, the report is ready.");
        let request = seen.recv().unwrap();
        assert!(request.contains("You edit text."));
        assert!(request.contains("Instruction: make it formal"));
        assert!(online_rewrite(endpoint(&url, ""), "text".into(), "shorter".into()).is_err());
    }

    #[test]
    fn speech_posts_the_recording_as_a_form() {
        let folder = tempfile::tempdir().unwrap();
        let wav = folder.path().join("a.wav");
        std::fs::write(&wav, vec![7u8; 44 + 32_000]).unwrap();
        let (url, seen) = serve(200, r#"{"text":" hello world ","language":"en"}"#.into());
        let transcript = online_transcribe(
            endpoint(&url, "whisper-1"),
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
        let request = seen.recv().unwrap();
        assert!(request.starts_with("POST /v1/audio/transcriptions "));
        assert!(request.contains("name=\"model\"\r\n\r\nwhisper-1\r\n"));
        assert!(request.contains("name=\"language\"\r\n\r\nen\r\n"));
        assert!(request.contains("name=\"prompt\"\r\n\r\nZorvathinjected\r\n"));
        assert!(request.contains("filename=\"audio.wav\""));
        assert!(
            online_transcribe(endpoint(&url, ""), wav.to_str().unwrap().into(), None, None)
                .is_err()
        );
    }
}
