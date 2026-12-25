use crate::system_llm::{check_edit, edit_max_tokens, edited, result, tuned};
use crate::{CleanupOptions, CleanupResult, MobileError, Transcript};
use hushpen_core::cleanup::{guard, outcome::Outcome};
use hushpen_core::endpoint::{self, Target};
use hushpen_core::llm_prompt::{self, COMMAND_SYSTEM, cleanup_prompt};
use hushpen_store::net::client::{Answer, Client, Failure};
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
    client: Client,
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
        &call.get(&call.target.models_url(), MAX_MODELS_BYTES)?,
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
        audio_ms: audio.len().saturating_sub(44) as u64 / 32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_store::net::test_server::{Req, TestServer, respond};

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
                "Use https. Plain http works only for this phone.",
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
