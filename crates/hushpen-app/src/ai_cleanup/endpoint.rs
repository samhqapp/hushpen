//! The cleanup step that asks the user's OpenAI-compatible endpoint instead of the local model.

use super::{Attempt, Cleaner, Progress, edit_max_tokens, max_tokens};
use crate::controller::CancelToken;
use crate::net::endpoint::{Config, Kind, Transport};
use crate::storage::Storage;
use hushpen_core::endpoint::transcript_user;
use hushpen_core::error::ENDPOINT_FAILED;
use hushpen_core::llm_prompt::{
    COMMAND_SYSTEM, Profile, Target, Tuned, cleanup_prompt, command_user,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// The transport enforces the timeout itself. This is the margin after which the step stops
/// waiting for a transport that did not.
const GRACE: Duration = Duration::from_millis(500);

pub struct EndpointCleaner {
    transport: Arc<dyn Transport>,
    config: Config,
    profile: Tuned,
    /// The last request got an HTTP 4xx that a retry would get again (not 408 or 429).
    refused: AtomicBool,
}

impl EndpointCleaner {
    /// A cleaner with the General profile.
    pub fn new(transport: Arc<dyn Transport>, config: Config) -> Self {
        Self {
            transport,
            config,
            profile: Tuned::built_in(Profile::General),
            refused: AtomicBool::new(false),
        }
    }

    /// True when the last request was refused for good: the same request fails again.
    pub fn refused(&self) -> bool {
        self.refused.load(Ordering::Acquire)
    }

    pub fn with_profile(self, profile: Tuned) -> Self {
        Self { profile, ..self }
    }

    /// The endpoint as the settings and the secrets file hold it now.
    pub fn from_storage(storage: &Storage, transport: Arc<dyn Transport>) -> Self {
        let text = |key: &str| {
            storage
                .settings
                .get(key)
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default()
        };
        Self::new(
            transport,
            Config {
                url: text("cleanup.llm.endpointUrl"),
                model: text("cleanup.llm.endpointModel"),
                key: storage.secrets.endpoint_api_key(),
                timeout: Duration::ZERO,
            },
        )
        .with_profile(super::profile(storage))
    }
}

impl Cleaner for EndpointCleaner {
    fn set_profile(&mut self, profile: Tuned) {
        self.profile = profile;
    }

    fn prepare(&self, _: &CancelToken, _: &Progress) -> Result<(), String> {
        Ok(())
    }

    fn clean(
        &self,
        text: &str,
        keep: &[String],
        timeout: Duration,
        token: &CancelToken,
    ) -> Attempt {
        self.ask(
            cleanup_prompt(Target::Endpoint, &self.profile, keep).system(),
            transcript_user(text),
            max_tokens(text),
            timeout,
            token,
        )
    }

    fn edit(
        &self,
        instruction: &str,
        selection: &str,
        timeout: Duration,
        token: &CancelToken,
    ) -> Attempt {
        self.ask(
            COMMAND_SYSTEM.to_owned(),
            command_user(instruction, selection),
            edit_max_tokens(selection),
            timeout,
            token,
        )
    }
}

impl EndpointCleaner {
    fn ask(
        &self,
        system: String,
        user: String,
        tokens: u32,
        timeout: Duration,
        token: &CancelToken,
    ) -> Attempt {
        let (sender, receiver) = channel();
        let sender = Arc::new(sender);
        // A crashed transport must still disconnect the receiver.
        let wake = Arc::downgrade(&sender);
        token.on_cancel(move || {
            if let Some(sender) = wake.upgrade() {
                let _ = sender.send(None);
            }
        });
        let transport = Arc::clone(&self.transport);
        let config = Config {
            timeout,
            ..self.config.clone()
        };
        let began = Instant::now();
        let spawned = std::thread::Builder::new()
            .name("endpoint-cleanup".into())
            .spawn(move || {
                let _ = sender.send(Some(transport.complete(&config, &system, &user, tokens)));
            });
        if spawned.is_err() {
            return Attempt::Failed(ENDPOINT_FAILED.to_owned());
        }
        let result = if timeout.is_zero() {
            receiver.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            receiver.recv_timeout((timeout + GRACE).saturating_sub(began.elapsed()))
        };
        let refused = matches!(&result, Ok(Some(Err(failure)))
            if matches!(failure.kind, Kind::Status(status) if (400..500).contains(&status) && status != 408 && status != 429));
        self.refused.store(refused, Ordering::Release);
        match result {
            Ok(None) => Attempt::Cancelled,
            Ok(Some(Ok(text))) => {
                // Online endpoints give no separate server clock.
                let wall_ms = super::elapsed_ms(began);
                Attempt::Remote {
                    text,
                    compute_ms: wall_ms,
                    wall_ms,
                }
            }
            Ok(Some(Err(failure))) if failure.kind == Kind::Timeout => Attempt::TimedOut,
            Ok(Some(Err(failure))) => Attempt::Failed(failure.code().to_owned()),
            Err(RecvTimeoutError::Disconnected) => Attempt::Failed(ENDPOINT_FAILED.to_owned()),
            Err(RecvTimeoutError::Timeout) => Attempt::TimedOut,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::endpoint::Failure;
    use std::sync::Mutex;

    struct Scripted {
        answer: Mutex<Option<Result<String, Failure>>>,
        delay: Duration,
        seen: Mutex<Vec<(Config, String, String, u32)>>,
    }

    impl Scripted {
        fn new(answer: Result<String, Failure>, delay: Duration) -> Arc<Self> {
            Arc::new(Self {
                answer: Mutex::new(Some(answer)),
                delay,
                seen: Mutex::default(),
            })
        }
    }

    impl Transport for Scripted {
        fn test_connection(&self, _: &Config) -> Result<(), Failure> {
            unreachable!("a cleanup never tests the connection")
        }

        fn complete(
            &self,
            config: &Config,
            system: &str,
            user: &str,
            max_tokens: u32,
        ) -> Result<String, Failure> {
            self.seen.lock().unwrap().push((
                config.clone(),
                system.to_owned(),
                user.to_owned(),
                max_tokens,
            ));
            std::thread::sleep(self.delay);
            self.answer.lock().unwrap().take().unwrap()
        }
    }

    fn failure(kind: Kind) -> Failure {
        Failure {
            kind,
            host: "localhost".into(),
        }
    }

    fn cleaner(transport: &Arc<Scripted>) -> EndpointCleaner {
        EndpointCleaner::new(
            transport.clone(),
            Config {
                url: "http://localhost:11434/v1".into(),
                model: "stub-model".into(),
                key: Some("sk-test-123".into()),
                timeout: Duration::ZERO,
            },
        )
    }

    #[test]
    fn the_request_carries_the_wrapped_text_the_timeout_and_the_key() {
        let transport = Scripted::new(Ok("Hello.".into()), Duration::ZERO);
        let attempt = cleaner(&transport).clean(
            "a <b> c",
            &[],
            Duration::from_millis(6_000),
            &CancelToken::default(),
        );
        assert!(
            matches!(attempt, Attempt::Remote {text, compute_ms, wall_ms} if text == "Hello." && compute_ms == wall_ms)
        );
        let seen = transport.seen.lock().unwrap();
        let (config, system, user, tokens) = &seen[0];
        assert_eq!(config.model, "stub-model");
        assert_eq!(config.key.as_deref(), Some("sk-test-123"));
        assert_eq!(config.timeout, Duration::from_millis(6_000));
        assert_eq!(system, &general(&[]));
        assert_eq!(user, "<transcript>a &lt;b&gt; c</transcript>");
        assert_eq!(*tokens, max_tokens("a <b> c"));
    }

    #[test]
    fn the_keep_words_go_to_the_endpoint_in_the_system_prompt() {
        let transport = Scripted::new(Ok("Hello.".into()), Duration::ZERO);
        cleaner(&transport).clean(
            "hello",
            &["Wednesbury".to_owned()],
            Duration::from_secs(6),
            &CancelToken::default(),
        );
        let seen = transport.seen.lock().unwrap();
        assert_eq!(seen[0].1, general(&["Wednesbury".to_owned()]));
    }

    fn general(keep: &[String]) -> String {
        cleanup_prompt(Target::Endpoint, &Tuned::built_in(Profile::General), keep).system()
    }

    #[test]
    fn the_profile_prompt_goes_to_the_endpoint_as_the_prompt_sheet_shows_it() {
        let transport = Scripted::new(Ok("Hello.".into()), Duration::ZERO);
        let mut tuned = Tuned::built_in(Profile::Notes);
        tuned.prompt = "List what I say.".into();
        cleaner(&transport).with_profile(tuned.clone()).clean(
            "hello",
            &[],
            Duration::from_secs(6),
            &CancelToken::default(),
        );
        let seen = transport.seen.lock().unwrap();
        let shown = cleanup_prompt(Target::Endpoint, &tuned, &[]);
        assert_eq!(seen[0].1, shown.system());
        assert!(seen[0].1.starts_with("List what I say. The text to clean"));
    }

    #[test]
    fn an_edit_sends_the_instruction_and_the_selection_with_the_command_prompt() {
        let transport = Scripted::new(Ok("EDITED TEXT".into()), Duration::ZERO);
        let attempt = cleaner(&transport).edit(
            "make this formal",
            "hey can you send me the file",
            Duration::from_secs(6),
            &CancelToken::default(),
        );
        assert!(matches!(attempt, Attempt::Remote {text, ..} if text == "EDITED TEXT"));
        let seen = transport.seen.lock().unwrap();
        let (config, system, user, tokens) = &seen[0];
        assert_eq!(config.timeout, Duration::from_secs(6));
        assert_eq!(system, COMMAND_SYSTEM);
        assert_eq!(
            user,
            &command_user("make this formal", "hey can you send me the file")
        );
        assert_eq!(*tokens, edit_max_tokens("hey can you send me the file"));
    }

    #[test]
    fn a_timeout_from_the_transport_is_a_timeout() {
        let transport = Scripted::new(Err(failure(Kind::Timeout)), Duration::ZERO);
        let attempt =
            cleaner(&transport).clean("text", &[], Duration::from_secs(6), &CancelToken::default());
        assert_eq!(attempt, Attempt::TimedOut);
    }

    #[test]
    fn every_other_failure_carries_the_endpoint_code() {
        for kind in [Kind::Down, Kind::Status(500), Kind::BadReply] {
            let transport = Scripted::new(Err(failure(kind)), Duration::ZERO);
            let attempt = cleaner(&transport).clean(
                "text",
                &[],
                Duration::from_secs(6),
                &CancelToken::default(),
            );
            assert_eq!(
                attempt,
                Attempt::Failed("ENDPOINT_FAILED".into()),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn only_a_client_error_that_repeats_marks_the_request_refused() {
        for (status, refused) in [
            (400, true),
            (404, true),
            (408, false),
            (429, false),
            (500, false),
        ] {
            let transport = Scripted::new(Err(failure(Kind::Status(status))), Duration::ZERO);
            let cleaner = cleaner(&transport);
            cleaner.clean("text", &[], Duration::from_secs(6), &CancelToken::default());
            assert_eq!(cleaner.refused(), refused, "{status}");
        }
    }

    #[test]
    fn an_indefinite_wait_accepts_an_answer_after_the_grace_period() {
        let transport = Scripted::new(Ok("late".into()), GRACE + Duration::from_millis(150));
        let attempt =
            cleaner(&transport).clean("text", &[], Duration::ZERO, &CancelToken::default());
        assert!(
            matches!(attempt, Attempt::Remote { ref text, .. } if text == "late"),
            "{attempt:?}"
        );
    }

    #[test]
    fn a_transport_that_ignores_its_timeout_is_given_up_on() {
        let transport = Scripted::new(Ok("late".into()), Duration::from_secs(3));
        let began = Instant::now();
        let attempt = cleaner(&transport).clean(
            "text",
            &[],
            Duration::from_millis(200),
            &CancelToken::default(),
        );
        assert_eq!(attempt, Attempt::TimedOut);
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_cancel_ends_the_wait_at_once() {
        let transport = Scripted::new(Ok("late".into()), Duration::from_secs(3));
        let token = CancelToken::default();
        token.cancel();
        let began = Instant::now();
        let attempt = cleaner(&transport).clean("text", &[], Duration::ZERO, &token);
        assert_eq!(attempt, Attempt::Cancelled);
        // The transport answers after 3 s; anything well under that proves cancel woke the wait.
        assert!(began.elapsed() < Duration::from_millis(500));
    }
}
