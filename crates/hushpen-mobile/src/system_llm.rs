use crate::cancels::{Cancels, Watch};
use crate::clean_pieces::{clean_parts, clean_pieces};
use crate::{LocalCleanup, MobileError, lock};
use hushpen_core::cleanup::{self, guard, outcome::Outcome};
use hushpen_core::llm_prompt::{self, COMMAND_SYSTEM, Profile, Tuned, valid_prompt};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CLEANUP_TIMEOUT: Duration = Duration::from_secs(30);

/// The native app provides its system model. Calls run off the UI thread.
#[uniffi::export(with_foreign)]
pub trait SystemLlm: Send + Sync {
    fn available(&self) -> bool;
    fn cleanup(&self, text: String, instructions: String) -> Result<String, MobileError>;
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanupResult {
    pub text: String,
    pub outcome: String,
}

/// One part of a selected text that is cleaned part by part.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanupPart {
    /// This part as it was. All parts joined are the whole text, with every space and line break.
    pub original: String,
    /// What takes its place: the same words with every outcome but `used`.
    pub text: String,
    /// The outcomes of [`CleanupResult`]. With `off` there was nothing to clean in this part.
    pub outcome: String,
}

/// Follows a text that is cleaned part by part. The calls come one after the other, on the thread
/// that started the cleanup.
#[uniffi::export(with_foreign)]
pub trait CleanupParts: Send + Sync {
    /// How many parts the text has. This comes first, before a model loads.
    fn begin(&self, count: u32);
    /// The next part is finished, in the order of the text. None comes after a cancel.
    fn done(&self, part: CleanupPart);
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanupOptions {
    pub rules: bool,
    pub spoken_punctuation: bool,
    pub profile: String,
    /// A person selected this text to clean it. Only a model changes it, never the rules. Its line
    /// breaks and the space around it stay, and it comes back unchanged with every outcome but
    /// `used`. Without a model the outcome is `unavailable`. When one piece is rejected, the whole
    /// text is `guard_rejected`. `off` means that no line needed a model, such as in a short list.
    #[uniffi(default = false)]
    pub selected_text: bool,
    /// Language reported for this recording, or the fixed dictation language.
    #[uniffi(default = "")]
    pub language: String,
}

impl CleanupOptions {
    pub(crate) fn english(&self, raw: &str, local: Option<&LocalCleanup>) -> bool {
        if !self.selected_text && !matches!(self.language.as_str(), "" | "auto" | "und") {
            return self.language == "en";
        }
        local.map_or_else(
            || hushpen_core::language::reads_as_english(raw),
            |model| model.english_text(raw, self.selected_text),
        )
    }

    pub(crate) fn profile(&self) -> Result<Profile, MobileError> {
        Profile::parse(&self.profile).ok_or_else(|| MobileError::invalid("unknown cleanup profile"))
    }

    pub(crate) fn rule_text(&self, raw: &str) -> Result<String, MobileError> {
        if raw.len() > 1024 * 1024 {
            return Err(MobileError::invalid("cleanup text exceeds 1 MiB"));
        }
        Ok(if self.rules {
            cleanup::clean(
                raw,
                &cleanup::Options {
                    spoken_punctuation: self.spoken_punctuation,
                },
            )
        } else {
            raw.trim().to_owned()
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanupProfile {
    pub key: String,
    pub label: String,
    pub prompt: String,
}

#[uniffi::export]
pub fn cleanup_profiles() -> Vec<CleanupProfile> {
    Profile::ALL
        .into_iter()
        // Auto follows the desktop app that gets the text. Nothing on a phone resolves it.
        .filter(|profile| *profile != Profile::Auto)
        .map(|profile| CleanupProfile {
            key: profile.key(),
            label: profile.label().into(),
            prompt: profile.prompt().into(),
        })
        .collect()
}

#[uniffi::export]
pub fn valid_cleanup_prompt(prompt: String) -> bool {
    valid_prompt(&prompt)
}

pub(crate) fn tuned(options: &CleanupOptions, prompt: String) -> Result<Tuned, MobileError> {
    let mut tuned = Tuned::built_in(options.profile()?);
    if valid_prompt(&prompt) {
        tuned.prompt = prompt;
    }
    Ok(tuned)
}

#[derive(uniffi::Object)]
pub struct SystemCleanup {
    system: Arc<dyn SystemLlm>,
    busy: Arc<AtomicBool>,
    local: Mutex<Option<Arc<LocalCleanup>>>,
    cancels: Arc<Cancels>,
}

struct Busy(Arc<AtomicBool>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[uniffi::export]
impl SystemCleanup {
    #[uniffi::constructor]
    pub fn new(system: Arc<dyn SystemLlm>) -> Arc<Self> {
        Arc::new(Self {
            system,
            busy: Arc::new(AtomicBool::new(false)),
            local: Mutex::new(None),
            cancels: Arc::new(Cancels::new()),
        })
    }

    pub fn clean(&self, raw: String) -> Result<CleanupResult, MobileError> {
        self.clean_for(raw, CLEANUP_TIMEOUT)
    }

    pub fn clean_with(
        &self,
        raw: String,
        options: CleanupOptions,
    ) -> Result<CleanupResult, MobileError> {
        self.clean_prompted(raw, options, String::new())
    }

    pub fn clean_prompted(
        &self,
        raw: String,
        options: CleanupOptions,
        prompt: String,
    ) -> Result<CleanupResult, MobileError> {
        let tuned = tuned(&options, prompt)?;
        let local = lock(&self.local).clone();
        let _loaded = local.as_deref().map(LocalCleanup::stay_loaded);
        let local = local.as_deref().map(|local| {
            let english = options.english(&raw, Some(local));
            (local, local.watch(), english)
        });
        let watch = self.cancels.watch();
        clean_pieces(&raw, &options, |piece| {
            let whole = options.selected_text;
            self.run(
                piece.to_owned(),
                CLEANUP_TIMEOUT,
                &tuned,
                watch,
                local,
                whole,
            )
        })
    }

    /// Cleans text that a person selected and gives each part to `parts` as soon as it is finished.
    /// A part that fails keeps its words and the others go on. The result is the whole text, and
    /// `used` when at least one part has words of the model. Only the profile of `options` counts.
    pub fn clean_parts(
        &self,
        raw: String,
        options: CleanupOptions,
        prompt: String,
        parts: Arc<dyn CleanupParts>,
    ) -> Result<CleanupResult, MobileError> {
        let tuned = tuned(&options, prompt)?;
        let local = lock(&self.local).clone();
        let _loaded = local.as_deref().map(LocalCleanup::stay_loaded);
        let local = local
            .as_deref()
            .map(|local| (local, local.watch(), local.english_text(&raw, true)));
        let watch = self.cancels.watch();
        clean_parts(
            &raw,
            // A part is selected text too: it is cleaned whole or keeps its words.
            |piece| {
                self.run(
                    piece.to_owned(),
                    CLEANUP_TIMEOUT,
                    &tuned,
                    watch,
                    local,
                    true,
                )
            },
            || watch.cancelled() || local.is_some_and(|(_, watch, _)| watch.cancelled()),
            parts.as_ref(),
        )
    }

    /// Ends the cleanup or edit that runs now, with the outcome `timeout`. Nothing can stop the model
    /// of the system itself: its answer is then dropped.
    pub fn cancel(&self) {
        self.cancels.cancel();
        if let Some(local) = lock(&self.local).as_ref() {
            local.cancel();
        }
    }

    pub fn rewrite(&self, text: String, instruction: String) -> Result<CleanupResult, MobileError> {
        check_edit(&text, &instruction)?;
        let user = llm_prompt::command_user(&instruction, &text);
        let watch = self.cancels.watch();
        let ask = self.ask(watch, user, COMMAND_SYSTEM.to_owned());
        let answer = self.invoke(CLEANUP_TIMEOUT, watch, ask);
        if watch.cancelled() {
            return Ok(result(text, Outcome::Timeout));
        }
        Ok(match answer {
            Ok(Some(Ok(output))) => edited(text, &output),
            Ok(None) => match lock(&self.local).clone() {
                Some(local) => local.rewrite(text, instruction)?,
                None => result(text, Outcome::Unavailable),
            },
            Ok(Some(Err(_))) => result(text, Outcome::Error),
            Err(outcome) => result(text, outcome),
        })
    }

    pub fn set_local(&self, local: Option<Arc<LocalCleanup>>) {
        *lock(&self.local) = local;
    }

    pub fn available(&self) -> bool {
        // No cancel counts here: this only asks.
        self.invoke(Duration::from_secs(2), Cancels::new().watch(), |system| {
            system.available()
        })
        .unwrap_or(false)
    }
}

impl SystemCleanup {
    fn clean_for(&self, raw: String, timeout: Duration) -> Result<CleanupResult, MobileError> {
        let local = lock(&self.local).clone();
        let rule = rule_text(&raw)?;
        let local = local
            .as_deref()
            .map(|local| (local, local.watch(), local.english_text(&raw, false)));
        self.run(
            rule,
            timeout,
            &Tuned::built_in(Profile::General),
            self.cancels.watch(),
            local,
            false,
        )
    }

    fn run(
        &self,
        rule: String,
        timeout: Duration,
        tuned: &Tuned,
        watch: Watch<'_>,
        local: Option<(&LocalCleanup, Watch<'_>, bool)>,
        whole: bool,
    ) -> Result<CleanupResult, MobileError> {
        if rule.len() > 1024 * 1024 {
            return Err(MobileError::invalid("cleanup text exceeds 1 MiB"));
        }
        if let Some((editor, local_watch, english)) = local
            && editor.prefers_editor(tuned, english)
        {
            return editor.run(rule, tuned, local_watch, english, whole);
        }
        let ask = self.ask(watch, rule.clone(), tuned.prompt.clone());
        let answer = self.invoke(timeout, watch, ask);
        if watch.cancelled() {
            return Ok(result(rule, Outcome::Timeout));
        }
        Ok(match answer {
            Ok(Some(Ok(output))) => match guard::check(&rule, &output) {
                Ok(text) => result(text, Outcome::Used),
                Err(_) => result(rule, Outcome::GuardRejected),
            },
            Ok(None) => match local {
                Some((local, watch, english)) => local.run(rule, tuned, watch, english, whole)?,
                None => result(rule, Outcome::Unavailable),
            },
            Ok(Some(Err(_))) => result(rule, Outcome::Error),
            Err(outcome) => result(rule, outcome),
        })
    }

    /// Asks the system model, unless it is not there or a cancel came since `watch` began: nobody
    /// waits for the answer then, and the model would keep the next cleanup out until it ends.
    fn ask(
        &self,
        watch: Watch<'_>,
        text: String,
        instructions: String,
    ) -> impl FnOnce(Arc<dyn SystemLlm>) -> Option<Result<String, MobileError>> + Send + 'static
    {
        let cancels = Arc::clone(&self.cancels);
        let start = watch.generation();
        move |system| {
            // The check for the model takes a moment, and the cancel often comes in it.
            (system.available() && cancels.watch().generation() == start)
                .then(|| system.cleanup(text, instructions))
        }
    }

    fn invoke<T: Send + 'static>(
        &self,
        timeout: Duration,
        watch: Watch<'_>,
        call: impl FnOnce(Arc<dyn SystemLlm>) -> T + Send + 'static,
    ) -> Result<T, Outcome> {
        if watch.cancelled() {
            return Err(Outcome::Timeout);
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(Outcome::Unavailable);
        }
        let busy = Busy(Arc::clone(&self.busy));
        let system = Arc::clone(&self.system);
        let (sender, receiver) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("hushpen-system-cleanup".into())
            .spawn(move || {
                let guard = busy;
                let output = call(system);
                drop(guard);
                let _ = sender.send(output);
            })
            .is_err()
        {
            return Err(Outcome::Error);
        }
        watch
            .wait(timeout, |time| match receiver.recv_timeout(time) {
                Ok(output) => Some(Ok(output)),
                Err(RecvTimeoutError::Disconnected) => Some(Err(Outcome::Error)),
                Err(RecvTimeoutError::Timeout) => None,
            })
            .unwrap_or(Err(Outcome::Timeout))
    }
}

/// Uses the same rule cleanup and output checks as desktop dictation.
#[uniffi::export]
pub fn clean_text(
    raw: String,
    system: Option<Arc<SystemCleanup>>,
) -> Result<CleanupResult, MobileError> {
    match system {
        Some(system) => system.clean(raw),
        None => Ok(result(rule_text(&raw)?, Outcome::Off)),
    }
}

#[uniffi::export]
pub fn clean_text_with(
    raw: String,
    system: Option<Arc<SystemCleanup>>,
    options: CleanupOptions,
) -> Result<CleanupResult, MobileError> {
    match system {
        Some(system) => system.clean_with(raw, options),
        None => {
            options.profile()?;
            if options.selected_text {
                return Ok(result(raw, Outcome::Unavailable));
            }
            Ok(result(options.rule_text(&raw)?, Outcome::Off))
        }
    }
}

#[uniffi::export]
pub fn clean_text_prompted(
    raw: String,
    system: Option<Arc<SystemCleanup>>,
    options: CleanupOptions,
    prompt: String,
) -> Result<CleanupResult, MobileError> {
    match system {
        Some(system) => system.clean_prompted(raw, options, prompt),
        None => clean_text_with(raw, None, options),
    }
}

pub(crate) fn check_edit(text: &str, instruction: &str) -> Result<(), MobileError> {
    if text.trim().is_empty() || instruction.trim().is_empty() {
        return Err(MobileError::invalid("there is no text or instruction"));
    }
    if text.len() > 1024 * 1024 || instruction.len() > 4096 {
        return Err(MobileError::invalid("the text or instruction is too long"));
    }
    Ok(())
}

pub(crate) fn edited(text: String, output: &str) -> CleanupResult {
    match guard::check_command(&text, &llm_prompt::clean_output(output)) {
        Ok(edit) => result(edit, Outcome::Used),
        Err(_) => result(text, Outcome::GuardRejected),
    }
}

pub(crate) fn edit_max_tokens(text: &str) -> u32 {
    let tokens = (text.chars().count() * 3 / 2 + 40).clamp(64, 1024);
    u32::try_from(tokens).unwrap_or(1024)
}

pub(crate) fn rule_text(raw: &str) -> Result<String, MobileError> {
    if raw.len() > 1024 * 1024 {
        return Err(MobileError::invalid("cleanup text exceeds 1 MiB"));
    }
    Ok(cleanup::clean(raw, &cleanup::Options::default()))
}

pub(crate) fn result(text: String, outcome: Outcome) -> CleanupResult {
    CleanupResult {
        text,
        outcome: outcome.key().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct System(bool, Result<String, MobileError>);

    impl SystemLlm for System {
        fn available(&self) -> bool {
            self.0
        }

        fn cleanup(&self, _: String, _: String) -> Result<String, MobileError> {
            self.1.clone()
        }
    }

    #[test]
    fn cleanup_uses_the_system_model_or_keeps_rule_text() {
        let raw = "um hello there".to_owned();
        let rule = clean_text(raw.clone(), None).unwrap();
        assert_eq!(
            (rule.text.as_str(), rule.outcome.as_str()),
            ("Hello there.", "off")
        );
        for (system, text, outcome) in [
            (
                System(true, Ok("Hello there!".into())),
                "Hello there!",
                "used",
            ),
            (
                System(false, Ok("unused".into())),
                "Hello there.",
                "unavailable",
            ),
            (
                System(true, Err(MobileError::failed("unavailable"))),
                "Hello there.",
                "error",
            ),
            (
                System(true, Ok("I cannot help.".into())),
                "Hello there.",
                "guard_rejected",
            ),
        ] {
            let cleaned =
                clean_text(raw.clone(), Some(SystemCleanup::new(Arc::new(system)))).unwrap();
            assert_eq!(
                (cleaned.text.as_str(), cleaned.outcome.as_str()),
                (text, outcome)
            );
        }
    }

    #[test]
    fn pre_cancelled_call_never_starts_the_system_model() {
        let cleanup = SystemCleanup::new(Arc::new(System(true, Ok("unused".into()))));
        let watch = cleanup.cancels.watch();
        cleanup.cancel();
        let (send, receive) = std::sync::mpsc::channel();
        let answer = cleanup.invoke(CLEANUP_TIMEOUT, watch, move |_| send.send(()));
        assert!(matches!(answer, Err(Outcome::Timeout)));
        assert!(!cleanup.busy.load(Ordering::Acquire));
        assert!(receive.recv().is_err());
    }

    #[test]
    fn a_cancel_ends_the_parts_of_the_system_model_too() {
        struct Loud(Mutex<Option<Arc<SystemCleanup>>>);
        impl SystemLlm for Loud {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, _: String) -> Result<String, MobileError> {
                if text.contains("second")
                    && let Some(cleanup) = lock(&self.0).as_ref()
                {
                    cleanup.cancel();
                }
                Ok(text.replace("part", "part!"))
            }
        }
        #[derive(Default)]
        struct Count(Mutex<Vec<String>>);
        impl CleanupParts for Count {
            fn begin(&self, count: u32) {
                lock(&self.0).push(count.to_string());
            }
            fn done(&self, part: CleanupPart) {
                lock(&self.0).push(part.text);
            }
        }
        let options = CleanupOptions {
            rules: true,
            spoken_punctuation: false,
            profile: "general".into(),
            selected_text: true,
            language: String::new(),
        };
        let model = Arc::new(Loud(Mutex::new(None)));
        let system = SystemCleanup::new(Arc::clone(&model) as Arc<dyn SystemLlm>);
        *lock(&model.0) = Some(Arc::clone(&system));
        let seen = Arc::new(Count::default());
        let raw = "the first part\n\nthe second part\n\nthe third part";
        let parts = Arc::clone(&seen) as Arc<dyn CleanupParts>;
        let done = system
            .clean_parts(raw.into(), options, String::new(), parts)
            .unwrap();
        *lock(&model.0) = None;
        assert_eq!(*lock(&seen.0), ["3", "the first part!\n\n"]);
        assert_eq!(
            done.text,
            "the first part!\n\nthe second part\n\nthe third part"
        );
        assert_eq!(done.outcome, "used");
    }

    #[test]
    fn options_choose_the_rules_and_the_profile_prompt() {
        struct Echo(Arc<std::sync::Mutex<Vec<String>>>);
        impl SystemLlm for Echo {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, instructions: String) -> Result<String, MobileError> {
                crate::lock(&self.0).push(instructions);
                Ok(text)
            }
        }
        let options = |rules, spoken_punctuation, profile: &str| CleanupOptions {
            rules,
            spoken_punctuation,
            profile: profile.into(),
            selected_text: false,
            language: String::new(),
        };
        let raw = " um hello comma there ";
        let text = |options| clean_text_with(raw.into(), None, options).unwrap().text;
        assert_eq!(text(options(true, true, "general")), "Hello, there.");
        assert_eq!(text(options(true, false, "general")), "Hello comma there.");
        assert_eq!(
            text(options(false, true, "general")),
            "um hello comma there"
        );
        assert!(clean_text_with(raw.into(), None, options(true, true, "poem")).is_err());
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let system = SystemCleanup::new(Arc::new(Echo(Arc::clone(&seen))));
        for profile in Profile::ALL {
            let cleaned = clean_text_with(
                raw.into(),
                Some(Arc::clone(&system)),
                options(false, true, &profile.key()),
            )
            .unwrap();
            assert_eq!(
                (cleaned.text.as_str(), cleaned.outcome.as_str()),
                ("um hello comma there", "used")
            );
        }
        assert_eq!(
            *crate::lock(&seen),
            Profile::ALL.map(|profile| profile.prompt().to_owned())
        );
        assert!(
            system
                .clean_with(raw.into(), options(true, true, "poem"))
                .is_err()
        );
    }

    #[test]
    fn a_timeout_keeps_rule_text_and_blocks_more_callbacks_until_the_first_returns() {
        struct Slow {
            finish: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
        }
        impl SystemLlm for Slow {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, _: String) -> Result<String, MobileError> {
                let (mutex, condition) = &*self.finish;
                let guard = crate::lock(mutex);
                let _guard = condition
                    .wait_timeout_while(guard, Duration::from_secs(1), |done| !*done)
                    .unwrap();
                Ok(text)
            }
        }
        let finish = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let cleanup = SystemCleanup::new(Arc::new(Slow {
            finish: Arc::clone(&finish),
        }));
        let first = cleanup
            .clean_for("hello there".into(), Duration::from_millis(10))
            .unwrap();
        assert_eq!(
            (first.text.as_str(), first.outcome.as_str()),
            ("Hello there.", "timeout")
        );
        let next = cleanup
            .clean_for("hello there".into(), Duration::from_millis(10))
            .unwrap();
        assert_eq!(next.outcome, "unavailable");
        *crate::lock(&finish.0) = true;
        finish.1.notify_all();
        let until = std::time::Instant::now() + Duration::from_secs(1);
        while cleanup.busy.load(Ordering::Acquire) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!cleanup.busy.load(Ordering::Acquire));
        assert_eq!(cleanup.clean("hello there".into()).unwrap().outcome, "used");
    }

    /// The cancel and the answer of a fast check can arrive in one wait, so the answer wins it.
    #[test]
    fn a_cancel_during_a_fast_check_is_a_timeout() {
        #[derive(Default)]
        struct Cancelling(Mutex<Option<Arc<SystemCleanup>>>);
        impl SystemLlm for Cancelling {
            fn available(&self) -> bool {
                // Long enough for the caller to be waiting, and well within one wait.
                std::thread::sleep(Duration::from_millis(20));
                if let Some(cleanup) = lock(&self.0).take() {
                    cleanup.cancel();
                }
                true
            }
            fn cleanup(&self, _: String, _: String) -> Result<String, MobileError> {
                unreachable!("cancelled")
            }
        }
        let model = Arc::new(Cancelling::default());
        let cleanup = SystemCleanup::new(Arc::clone(&model) as Arc<dyn SystemLlm>);
        *lock(&model.0) = Some(Arc::clone(&cleanup));
        assert_eq!(
            cleanup.clean("hello there".into()).unwrap().outcome,
            "timeout"
        );
    }

    #[test]
    fn a_cancel_during_the_check_never_starts_the_system_model() {
        struct Checking(mpsc::Sender<()>, Arc<AtomicBool>);
        impl SystemLlm for Checking {
            fn available(&self) -> bool {
                self.0.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(300));
                true
            }
            fn cleanup(&self, text: String, _: String) -> Result<String, MobileError> {
                self.1.store(true, Ordering::Release);
                Ok(text)
            }
        }
        let (checking, checked) = mpsc::channel();
        let asked = Arc::new(AtomicBool::new(false));
        let cleanup = SystemCleanup::new(Arc::new(Checking(checking, Arc::clone(&asked))));
        let running = Arc::clone(&cleanup);
        let job = std::thread::spawn(move || running.clean("hello there".into()));
        checked.recv_timeout(Duration::from_secs(5)).unwrap();
        cleanup.cancel();
        assert_eq!(job.join().unwrap().unwrap().outcome, "timeout");
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while cleanup.busy.load(Ordering::Acquire) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!cleanup.busy.load(Ordering::Acquire));
        assert!(!asked.load(Ordering::Acquire));
    }

    #[test]
    fn a_cancel_does_not_wait_for_the_answer_of_the_system_model() {
        struct Slow;
        impl SystemLlm for Slow {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, _: String) -> Result<String, MobileError> {
                std::thread::sleep(Duration::from_secs(3));
                Ok(text)
            }
        }
        let cleanup = SystemCleanup::new(Arc::new(Slow));
        let options = CleanupOptions {
            rules: true,
            spoken_punctuation: false,
            profile: "general".into(),
            selected_text: false,
            language: String::new(),
        };
        let running = Arc::clone(&cleanup);
        let job = std::thread::spawn(move || running.clean_with("hello there".into(), options));
        std::thread::sleep(Duration::from_millis(200));
        let asked = std::time::Instant::now();
        cleanup.cancel();
        assert_eq!(job.join().unwrap().unwrap().outcome, "timeout");
        assert!(asked.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_custom_prompt_reaches_the_system_model_and_a_bad_one_keeps_the_profile() {
        struct Recording(Arc<std::sync::Mutex<Vec<String>>>);
        impl SystemLlm for Recording {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, instructions: String) -> Result<String, MobileError> {
                crate::lock(&self.0).push(instructions);
                Ok(text)
            }
        }
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let system = SystemCleanup::new(Arc::new(Recording(Arc::clone(&seen))));
        let options = || CleanupOptions {
            rules: true,
            spoken_punctuation: true,
            profile: "email".into(),
            selected_text: false,
            language: String::new(),
        };
        for prompt in [
            "Write like a pirate.".to_owned(),
            "  ".into(),
            "x".repeat(llm_prompt::PROMPT_MAX_CHARS + 1),
        ] {
            let cleaned = clean_text_prompted(
                "um hello".into(),
                Some(Arc::clone(&system)),
                options(),
                prompt,
            )
            .unwrap();
            assert_eq!(cleaned.outcome, "used");
        }
        assert_eq!(
            *crate::lock(&seen),
            [
                "Write like a pirate.",
                Profile::Email.prompt(),
                Profile::Email.prompt()
            ]
        );
        let off = clean_text_prompted("um hello".into(), None, options(), "Anything.".into());
        assert_eq!(off.unwrap().outcome, "off");
        assert_eq!(
            cleanup_profiles()
                .into_iter()
                .map(|profile| profile.key)
                .collect::<Vec<_>>(),
            [
                "general", "message", "email", "notes", "prompt", "research", "writing"
            ]
        );
        assert!(valid_cleanup_prompt("Fix it.".into()));
        assert!(!valid_cleanup_prompt(" ".into()));
    }

    #[test]
    fn rewrite_sends_the_command_prompt_and_keeps_the_text_when_it_cannot_edit() {
        struct Editor(Arc<std::sync::Mutex<Vec<(String, String)>>>);
        impl SystemLlm for Editor {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, instructions: String) -> Result<String, MobileError> {
                crate::lock(&self.0).push((text, instructions));
                Ok("<think></think>Dear team, the report is ready.".into())
            }
        }
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let system = SystemCleanup::new(Arc::new(Editor(Arc::clone(&seen))));
        let done = system
            .rewrite("hey the report is ready".into(), "make it formal".into())
            .unwrap();
        assert_eq!(
            (done.text.as_str(), done.outcome.as_str()),
            ("Dear team, the report is ready.", "used")
        );
        assert_eq!(
            *crate::lock(&seen),
            [(
                "Instruction: make it formal\n\nText:\nhey the report is ready".to_owned(),
                COMMAND_SYSTEM.to_owned()
            )]
        );
        let none = SystemCleanup::new(Arc::new(System(false, Ok("unused".into()))));
        let kept = none.rewrite("keep me".into(), "shorter".into()).unwrap();
        assert_eq!(
            (kept.text.as_str(), kept.outcome.as_str()),
            ("keep me", "unavailable")
        );
        assert!(none.rewrite(" ".into(), "shorter".into()).is_err());
        assert!(none.rewrite("text".into(), String::new()).is_err());
        assert_eq!(edit_max_tokens("hi"), 64);
        assert_eq!(edit_max_tokens(&"word ".repeat(400)), 1024);
    }
}
