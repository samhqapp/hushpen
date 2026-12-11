//! Model discovery, speech transcription, and cleanup for configured endpoints.
//! The URL is checked before a socket opens, redirects are never
//! followed, and every request ends in one [`record`](super::record) line with the host only.
//!
//! The API key goes into one header and nowhere else: not into a log line, an error text, or
//! the `Debug` output of [`Config`].

use super::{Purpose, record};
use hushpen_core::endpoint::{
    Target, UrlError, chat_body, check_url, host_of_url, messages_body, messages_reply_text,
    reply_text,
};
use hushpen_core::error::ENDPOINT_FAILED;
use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;
use ureq::http::Response;

/// A reply bigger than this is not a chat completion for a dictation.
const MAX_REPLY_BYTES: u64 = 256 * 1024;
/// OpenRouter lists about 500 models in about 1 MB.
const MAX_MODELS_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct Config {
    pub url: String,
    pub model: String,
    pub key: Option<String>,
    /// The longest a whole request may take, from connect to the last byte.
    pub timeout: Duration,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("model", &self.model)
            .field("key_set", &self.key.is_some())
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// How a request failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The URL was refused before any socket opened.
    Blocked(UrlError),
    Timeout,
    /// Nothing answered: refused, reset, or no route.
    Down,
    Status(u16),
    /// The endpoint answered in an unexpected format.
    BadReply,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub kind: Kind,
    /// The host the request was for, or `-` when none could be read.
    pub host: String,
}

impl Failure {
    pub fn code(&self) -> &'static str {
        ENDPOINT_FAILED
    }

    /// The words Settings shows next to the code. No URL, no key.
    pub fn reason(&self) -> String {
        match self.kind {
            Kind::Blocked(error) => error.reason().to_owned(),
            Kind::Timeout => "The endpoint did not answer in time.".to_owned(),
            Kind::Down => "The endpoint could not be reached.".to_owned(),
            Kind::Status(401 | 403) => {
                "The API key is invalid, revoked, or lacks permission.".to_owned()
            }
            Kind::Status(status) => format!("The endpoint answered with HTTP {status}."),
            Kind::BadReply => "The endpoint sent an invalid response.".to_owned(),
        }
    }

    /// The result column of `hookctl net`.
    fn result(&self) -> String {
        match self.kind {
            Kind::Blocked(UrlError::NeedsHttps) => "blocked: https is needed".to_owned(),
            Kind::Blocked(UrlError::Empty) => "blocked: no url".to_owned(),
            Kind::Blocked(UrlError::Invalid) => "blocked: invalid url".to_owned(),
            Kind::Timeout => "failed: timeout".to_owned(),
            Kind::Down => "failed: unreachable".to_owned(),
            Kind::Status(status) => format!("failed: http {status}"),
            Kind::BadReply => "failed: bad reply".to_owned(),
        }
    }
}

/// What talks to the endpoint. The real one is [`UreqTransport`]; tests pass a fake.
pub trait Transport: Send + Sync {
    /// `GET {url}/models`: whether the endpoint answers.
    fn test_connection(&self, config: &Config) -> Result<(), Failure>;

    /// The model catalog as returned by the provider.
    fn models(&self, config: &Config) -> Result<String, Failure> {
        self.test_connection(config).map(|()| String::new())
    }

    /// Speech transcription. Cleanup-only transports can decline audio.
    fn transcribe(
        &self,
        config: &Config,
        _wav_bytes: &[u8],
        _language: Option<&str>,
        _prompt: Option<&str>,
    ) -> Result<String, Failure> {
        Err(Failure {
            kind: Kind::BadReply,
            host: host_of_url(&config.url).unwrap_or_else(|| "-".to_owned()),
        })
    }

    /// One chat completion with the cleanup prompt. `user` is already wrapped.
    fn complete(
        &self,
        config: &Config,
        system: &str,
        user: &str,
        max_tokens: u32,
    ) -> Result<String, Failure>;
}

pub struct UreqTransport;

impl Transport for UreqTransport {
    fn test_connection(&self, config: &Config) -> Result<(), Failure> {
        exchange(config, |target, agent| {
            let response = get_models(config, target, agent)?;
            ok_status(response.status().as_u16())
        })
    }

    fn models(&self, config: &Config) -> Result<String, Failure> {
        exchange(config, |target, agent| {
            read_reply(get_models(config, target, agent)?, MAX_MODELS_BYTES)
        })
    }

    fn complete(
        &self,
        config: &Config,
        system: &str,
        user: &str,
        max_tokens: u32,
    ) -> Result<String, Failure> {
        exchange(config, |target, agent| {
            post_completion(config, target, agent, system, user, max_tokens)
        })
    }

    fn transcribe(
        &self,
        config: &Config,
        wav_bytes: &[u8],
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String, Failure> {
        exchange(config, |target, agent| {
            let boundary = format!("hushpen-{:016x}", RandomState::new().hash_one(()));
            let body = multipart(&boundary, &config.model, wav_bytes, language, prompt);
            let request = agent
                .post(format!("{}/audio/transcriptions", target.base))
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                );
            let response = authenticate(request, target, config)
                .send(body.as_slice())
                .map_err(|error| kind_of(&error))?;
            let text = read_reply(response, MAX_REPLY_BYTES)?;
            let json: serde_json::Value =
                serde_json::from_str(&text).map_err(|_| Kind::BadReply)?;
            json["text"]
                .as_str()
                .map(str::to_owned)
                .ok_or(Kind::BadReply)
        })
    }
}

fn authenticate<B>(
    request: ureq::RequestBuilder<B>,
    target: &Target,
    config: &Config,
) -> ureq::RequestBuilder<B> {
    if target.is_anthropic() {
        let request = request.header("anthropic-version", "2023-06-01");
        match &config.key {
            Some(key) => request.header("x-api-key", key.as_str()),
            None => request,
        }
    } else if let Some(key) = &config.key {
        request.header("Authorization", format!("Bearer {key}"))
    } else {
        request
    }
}

fn get_models(
    config: &Config,
    target: &Target,
    agent: &ureq::Agent,
) -> Result<Response<ureq::Body>, Kind> {
    authenticate(agent.get(target.models_url()), target, config)
        .call()
        .map_err(|error| kind_of(&error))
}

fn post_completion(
    config: &Config,
    target: &Target,
    agent: &ureq::Agent,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> Result<String, Kind> {
    let body = if target.is_anthropic() {
        messages_body(&config.model, system, user, max_tokens)
    } else {
        chat_body(&config.model, system, user, max_tokens)
    };
    let request = agent
        .post(target.chat_url())
        .header("Content-Type", "application/json");
    let response = authenticate(request, target, config)
        .send(body)
        .map_err(|error| kind_of(&error))?;
    let text = read_reply(response, MAX_REPLY_BYTES)?;
    if target.is_anthropic() {
        messages_reply_text(&text)
    } else {
        reply_text(&text)
    }
    .ok_or(Kind::BadReply)
}

fn multipart(
    boundary: &str,
    model: &str,
    wav: &[u8],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav.len() + 1024);
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    };
    field("model", model);
    if let Some(lang) = language
        .map(str::trim)
        .filter(|lang| !lang.is_empty() && *lang != "auto")
    {
        field("language", lang);
    }
    if let Some(prompt) = prompt.filter(|prompt| !prompt.is_empty()) {
        field("prompt", prompt);
    }
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

fn read_reply(mut response: Response<ureq::Body>, limit: u64) -> Result<String, Kind> {
    ok_status(response.status().as_u16())?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()
        .map_err(|error| kind_of(&error))
}

fn ok_status(status: u16) -> Result<(), Kind> {
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(Kind::Status(status))
    }
}

fn kind_of(error: &ureq::Error) -> Kind {
    match error {
        ureq::Error::Timeout(_) => Kind::Timeout,
        _ => Kind::Down,
    }
}

/// Checks the URL, runs `call` on a fresh agent, and records the result.
fn exchange<T>(
    config: &Config,
    call: impl FnOnce(&Target, &ureq::Agent) -> Result<T, Kind>,
) -> Result<T, Failure> {
    let target = match check_url(&config.url) {
        Ok(target) => target,
        Err(error) => {
            let failure = Failure {
                kind: Kind::Blocked(error),
                host: host_of_url(&config.url).unwrap_or_else(|| "-".to_owned()),
            };
            settle(&failure);
            return Err(failure);
        }
    };
    let agent = agent(&target, config.timeout);
    match call(&target, &agent) {
        Ok(value) => {
            record(Purpose::Endpoint, &target.host, "ok");
            Ok(value)
        }
        Err(kind) => {
            let failure = Failure {
                kind,
                host: target.host,
            };
            settle(&failure);
            Err(failure)
        }
    }
}

fn settle(failure: &Failure) {
    let result = failure.result();
    record(Purpose::Endpoint, &failure.host, &result);
    log::warn!("{ENDPOINT_FAILED} host={} {result}", failure.host);
}

fn agent(target: &Target, timeout: Duration) -> ureq::Agent {
    // Purpose::Endpoint. Host: the one the user typed (user-configured), plain http only for
    // loopback. A proxy from the environment would make the connect go to another host.
    let config = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .https_only(target.secure)
        .proxy(None)
        .timeout_global((!timeout.is_zero()).then_some(timeout))
        .user_agent(format!("Hushpen/{}", hushpen_core::BUILD_VERSION))
        .build();
    ureq::Agent::new_with_config(config)
}

#[cfg(test)]
mod tests {
    use super::super::test_server::{Req, TestServer, respond};
    use super::*;
    use std::net::TcpStream;
    use std::time::Instant;

    /// Built from parts so the network audit does not read a test host as a call site.
    fn plain(host: &str) -> String {
        format!("http://{host}/v1")
    }

    fn config(url: String) -> Config {
        Config {
            url,
            model: "stub-model".to_owned(),
            key: Some("sk-test-123".to_owned()),
            timeout: Duration::from_secs(2),
        }
    }

    fn chat_reply(text: &str) -> String {
        serde_json::json!({"choices": [{"message": {"role": "assistant", "content": text}}]})
            .to_string()
    }

    fn answer(request: &Req, stream: &mut TcpStream) {
        if request.path.ends_with("/models") {
            respond(stream, "200 OK", &[], br#"{"data":[]}"#);
        } else {
            respond(
                stream,
                "200 OK",
                &[("Content-Type", "application/json".to_owned())],
                chat_reply("Meet on Wednesday.").as_bytes(),
            );
        }
    }

    #[test]
    fn a_connection_test_gets_models_with_the_bearer_key() {
        let server = TestServer::start(answer);
        let transport = UreqTransport;
        transport
            .test_connection(&config(server.url("/v1")))
            .unwrap();
        let seen = server.seen();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].method, "GET");
        assert_eq!(seen[0].path, "/v1/models");
        assert_eq!(seen[0].header("authorization"), Some("Bearer sk-test-123"));
        assert_eq!(
            seen[0].header("user-agent"),
            Some(format!("Hushpen/{}", hushpen_core::BUILD_VERSION).as_str())
        );
    }

    #[test]
    fn a_cleanup_posts_the_model_the_wrapped_text_and_the_key() {
        let server = TestServer::start(answer);
        let mut config = config(server.url("/v1"));
        config.timeout = Duration::ZERO;
        let text = UreqTransport
            .complete(
                &config,
                "system words",
                "<transcript>um hello</transcript>",
                64,
            )
            .unwrap();
        assert_eq!(text, "Meet on Wednesday.");
        let seen = server.seen();
        assert_eq!(seen[0].method, "POST");
        assert_eq!(seen[0].path, "/v1/chat/completions");
        assert_eq!(seen[0].header("authorization"), Some("Bearer sk-test-123"));
        let body: serde_json::Value = serde_json::from_str(&seen[0].body).unwrap();
        assert_eq!(body["model"], "stub-model");
        assert_eq!(body["temperature"], 0);
        assert_eq!(
            body["messages"][1]["content"],
            "<transcript>um hello</transcript>"
        );
    }

    #[test]
    fn anthropic_models_and_messages_use_native_auth_and_protocol() {
        let server = TestServer::start(|request, stream| {
            if request.path == "/v1/models" {
                respond(stream, "200 OK", &[], br#"{"data":[]}"#);
            } else {
                respond(
                    stream,
                    "200 OK",
                    &[],
                    br#"{"content":[{"type":"text","text":"<transcript>Done.</transcript>"}]}"#,
                );
            }
        });
        let config = config(server.url("/v1"));
        // Select the real provider's protocol but keep both requests on loopback.
        let mut target = check_url(&config.url).unwrap();
        target.host = check_url(hushpen_core::online::EndpointProvider::Claude.base_url())
            .unwrap()
            .host;
        assert!(target.is_anthropic());
        let agent = agent(&target, config.timeout);
        let models = get_models(&config, &target, &agent).unwrap();
        assert_eq!(
            read_reply(models, MAX_MODELS_BYTES).unwrap(),
            r#"{"data":[]}"#
        );
        assert_eq!(
            post_completion(&config, &target, &agent, "rules", "dictation", 64).unwrap(),
            "Done."
        );
        let seen = server.seen();
        assert_eq!(seen[0].method, "GET");
        assert_eq!(seen[0].path, "/v1/models");
        assert_eq!(seen[1].method, "POST");
        assert_eq!(seen[1].path, "/v1/messages");
        for req in &seen {
            assert_eq!(req.header("x-api-key"), Some("sk-test-123"));
            assert_eq!(req.header("anthropic-version"), Some("2023-06-01"));
            assert_eq!(req.header("authorization"), None);
        }
        let body: serde_json::Value = serde_json::from_str(&seen[1].body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "model": "stub-model",
                "system": "rules",
                "messages": [{"role": "user", "content": "dictation"}],
                "max_tokens": 64,
            })
        );
        assert_eq!(
            messages_reply_text(r#"{"stop_reason":"max_tokens","content":[{"text":"part"}]}"#),
            None
        );
    }

    #[test]
    fn transcribe_posts_a_wav_and_optional_multipart_fields() {
        let server =
            TestServer::start(|_, stream| respond(stream, "200 OK", &[], br#"{"text":"Hello."}"#));
        let config = config(server.url("/v1/"));
        let wav = b"RIFF\0\0\0\0WAVE";
        assert_eq!(
            UreqTransport
                .transcribe(&config, wav, Some("en"), Some("Hushpen"))
                .unwrap(),
            "Hello."
        );
        UreqTransport
            .transcribe(&config, wav, Some("auto"), None)
            .unwrap();
        let seen = server.seen();
        for req in &seen {
            assert_eq!(req.method, "POST");
            assert_eq!(req.path, "/v1/audio/transcriptions");
            assert_eq!(req.header("authorization"), Some("Bearer sk-test-123"));
            let boundary = req
                .header("content-type")
                .unwrap()
                .strip_prefix("multipart/form-data; boundary=")
                .unwrap();
            assert!(req.body.starts_with(&format!("--{boundary}\r\n")));
            assert!(req.body.contains("name=\"model\"\r\n\r\nstub-model\r\n"));
            assert!(req.body.ends_with(&format!("name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF\0\0\0\0WAVE\r\n--{boundary}--\r\n")));
        }
        assert!(seen[0].body.contains("name=\"language\"\r\n\r\nen\r\n"));
        assert!(seen[0].body.contains("name=\"prompt\"\r\n\r\nHushpen\r\n"));
        assert!(!seen[1].body.contains("name=\"language\""));
        assert!(!seen[1].body.contains("name=\"prompt\""));
    }

    #[test]
    fn revoked_transcription_keys_report_the_problem_without_echoing_the_reply() {
        for status in ["401 Unauthorized", "403 Forbidden"] {
            let server =
                TestServer::start(move |_, stream| respond(stream, status, &[], b"sk-test-123"));
            let failure = UreqTransport
                .transcribe(&config(server.url("/v1")), b"wav", None, None)
                .unwrap_err();
            assert!(matches!(failure.kind, Kind::Status(401 | 403)));
            assert!(failure.reason().contains("revoked"));
            assert!(!failure.reason().contains("sk-test-123"));
        }
    }

    #[test]
    fn no_key_means_no_authorization_header() {
        let server = TestServer::start(answer);
        let mut config = config(server.url("/v1"));
        config.key = None;
        UreqTransport.test_connection(&config).unwrap();
        assert_eq!(server.seen()[0].header("authorization"), None);
    }

    #[test]
    fn a_url_that_needs_https_is_refused_before_any_request() {
        let server = TestServer::start(answer);
        let failure = UreqTransport
            .test_connection(&config(plain("10.0.0.2:11434")))
            .unwrap_err();
        assert_eq!(failure.kind, Kind::Blocked(UrlError::NeedsHttps));
        assert_eq!(failure.host, "10.0.0.2");
        assert_eq!(failure.code(), ENDPOINT_FAILED);
        assert!(failure.reason().contains("https"));
        assert!(!failure.reason().contains("10.0.0.2"));
        assert!(server.seen().is_empty());
    }

    #[test]
    fn an_empty_or_odd_url_is_refused_too() {
        for url in ["", "localhost:11434"] {
            let failure = UreqTransport
                .complete(&config(url.to_owned()), "s", "u", 8)
                .unwrap_err();
            assert!(matches!(failure.kind, Kind::Blocked(_)), "{url}");
        }
    }

    #[test]
    fn a_port_with_nothing_behind_it_is_unreachable_or_times_out() {
        let port = {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.local_addr().unwrap().port()
        };
        let failure = UreqTransport
            .test_connection(&config(format!("http://127.0.0.1:{port}/v1")))
            .unwrap_err();
        assert!(matches!(failure.kind, Kind::Down | Kind::Timeout));
        assert_eq!(failure.host, "127.0.0.1");
    }

    #[test]
    fn a_connection_refusal_is_classified_as_down() {
        let refused = ureq::Error::Io(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            "connection refused",
        ));
        assert_eq!(kind_of(&refused), Kind::Down);
    }

    #[test]
    fn a_slow_endpoint_times_out_at_the_configured_time() {
        let server = TestServer::start(|_, stream| {
            std::thread::sleep(Duration::from_secs(5));
            respond(stream, "200 OK", &[], b"{}");
        });
        let mut config = config(server.url("/v1"));
        config.timeout = Duration::from_millis(400);
        let began = Instant::now();
        let failure = UreqTransport.complete(&config, "s", "u", 8).unwrap_err();
        assert_eq!(failure.kind, Kind::Timeout);
        assert!(
            began.elapsed() < Duration::from_secs(2),
            "{:?}",
            began.elapsed()
        );
    }

    #[test]
    fn a_bad_status_a_bad_reply_and_a_redirect_are_failures() {
        let server = TestServer::start(|request, stream| match request.path.as_str() {
            "/v1/models" => respond(stream, "401 Unauthorized", &[], b"{}"),
            "/v1/chat/completions" => respond(stream, "200 OK", &[], b"not json"),
            _ => respond(
                stream,
                "302 Found",
                &[("Location", "http://127.0.0.1:1/".to_owned())],
                b"",
            ),
        });
        let config = config(server.url("/v1"));
        assert_eq!(
            UreqTransport.test_connection(&config).unwrap_err().kind,
            Kind::Status(401)
        );
        assert_eq!(
            UreqTransport
                .complete(&config, "s", "u", 8)
                .unwrap_err()
                .kind,
            Kind::BadReply
        );
        let mut elsewhere = config.clone();
        elsewhere.url = server.url("/other");
        assert_eq!(
            UreqTransport.test_connection(&elsewhere).unwrap_err().kind,
            Kind::Status(302)
        );
    }

    #[test]
    fn the_key_never_shows_in_a_debug_print_or_a_reason() {
        let config = config("http://localhost:1/v1".to_owned());
        assert!(!format!("{config:?}").contains("sk-test-123"));
        for kind in [
            Kind::Timeout,
            Kind::Down,
            Kind::Status(401),
            Kind::BadReply,
            Kind::Blocked(UrlError::NeedsHttps),
        ] {
            let failure = Failure {
                kind,
                host: "localhost".to_owned(),
            };
            assert!(!failure.reason().contains("sk-test"));
            assert!(!failure.result().contains("sk-test"));
        }
    }

    #[cfg(feature = "test-automation")]
    #[test]
    fn every_request_lands_in_the_network_log_with_purpose_host_and_result() {
        use hushpen_testhook::logs::net_entries;
        let server = TestServer::start(answer);
        UreqTransport
            .test_connection(&config(server.url("/v1")))
            .unwrap();
        let _ = UreqTransport.test_connection(&config(plain("10.0.0.7")));
        let entries = net_entries();
        assert!(
            entries
                .iter()
                .any(|e| e.purpose == "endpoint" && e.host == "127.0.0.1" && e.result == "ok")
        );
        assert!(entries.iter().any(|e| e.purpose == "endpoint"
            && e.host == "10.0.0.7"
            && e.result == "blocked: https is needed"));
    }
}
