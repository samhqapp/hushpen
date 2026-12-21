use crate::{LocalCleanup, MobileError, lock};
use hushpen_core::cleanup::{self, guard, outcome::Outcome};
use hushpen_core::llm_prompt::{
    self, CLEANUP_SYSTEM, COMMAND_SYSTEM, Controls, Profile, Tuned, valid_prompt,
};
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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanupOptions {
    pub rules: bool,
    pub spoken_punctuation: bool,
    pub profile: String,
}

impl CleanupOptions {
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
        .map(|profile| CleanupProfile {
            key: profile.key().into(),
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

pub(crate) enum Local {
    Tuned(Tuned),
    Instructions,
}

#[derive(uniffi::Object)]
pub struct SystemCleanup {
    system: Arc<dyn SystemLlm>,
    busy: Arc<AtomicBool>,
    local: Mutex<Option<Arc<LocalCleanup>>>,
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
        self.run(
            options.rule_text(&raw)?,
            tuned.prompt.clone(),
            CLEANUP_TIMEOUT,
            Local::Tuned(tuned),
        )
    }

    pub fn rewrite(&self, text: String, instruction: String) -> Result<CleanupResult, MobileError> {
        check_edit(&text, &instruction)?;
        let user = llm_prompt::command_user(&instruction, &text);
        let answer = self.invoke(CLEANUP_TIMEOUT, move |system| {
            system
                .available()
                .then(|| system.cleanup(user, COMMAND_SYSTEM.to_owned()))
        });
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
        self.invoke(Duration::from_secs(2), |system| system.available())
            .unwrap_or(false)
    }
}

impl SystemCleanup {
    pub(crate) fn ready_for_model(&self, path: &str) -> bool {
        self.available()
            || lock(&self.local)
                .as_ref()
                .is_some_and(|local| local.matches_model(path) && local.available())
    }

    fn clean_for(&self, raw: String, timeout: Duration) -> Result<CleanupResult, MobileError> {
        let rule = rule_text(&raw)?;
        self.run(
            rule,
            CLEANUP_SYSTEM.to_owned(),
            timeout,
            Local::Tuned(Tuned::built_in(Profile::General)),
        )
    }

    pub(crate) fn clean_with_instructions(
        &self,
        text: String,
        instructions: String,
    ) -> Result<CleanupResult, MobileError> {
        self.run(text, instructions, CLEANUP_TIMEOUT, Local::Instructions)
    }

    fn run(
        &self,
        rule: String,
        mut instructions: String,
        timeout: Duration,
        local_job: Local,
    ) -> Result<CleanupResult, MobileError> {
        if rule.len() > 1024 * 1024 || instructions.len() > 1024 * 1024 {
            return Err(MobileError::invalid(
                "cleanup text or instructions exceed 1 MiB",
            ));
        }
        let local_instructions = instructions.clone();
        if Controls::parse(&instructions).is_some() {
            instructions = format!("{CLEANUP_SYSTEM}\n{instructions}");
        }
        let input = rule.clone();
        let local = lock(&self.local).clone();
        Ok(
            match self.invoke(timeout, move |system| {
                system
                    .available()
                    .then(|| system.cleanup(input, instructions))
            }) {
                Ok(Some(Ok(output))) => match guard::check(&rule, &output) {
                    Ok(text) => result(text, Outcome::Used),
                    Err(_) => result(rule, Outcome::GuardRejected),
                },
                Ok(None) => match local {
                    Some(local) => match local_job {
                        Local::Tuned(tuned) => local.clean_tuned(rule, &tuned)?,
                        Local::Instructions => {
                            local.clean_with_instructions(rule, local_instructions)?
                        }
                    },
                    None => result(rule, Outcome::Unavailable),
                },
                Ok(Some(Err(_))) => result(rule, Outcome::Error),
                Err(outcome) => result(rule, outcome),
            },
        )
    }

    fn invoke<T: Send + 'static>(
        &self,
        timeout: Duration,
        call: impl FnOnce(Arc<dyn SystemLlm>) -> T + Send + 'static,
    ) -> Result<T, Outcome> {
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
        receiver.recv_timeout(timeout).map_err(|error| match error {
            RecvTimeoutError::Disconnected => Outcome::Error,
            RecvTimeoutError::Timeout => Outcome::Timeout,
        })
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

    #[test]
    fn rust_supplies_local_instructions_and_preserves_desktop_instructions_and_text() {
        struct Recording(Arc<std::sync::Mutex<Vec<(String, String)>>>);
        impl SystemLlm for Recording {
            fn available(&self) -> bool {
                true
            }
            fn cleanup(&self, text: String, instructions: String) -> Result<String, MobileError> {
                crate::lock(&self.0).push((text.clone(), instructions));
                Ok(text)
            }
        }
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let system = SystemCleanup::new(Arc::new(Recording(Arc::clone(&seen))));
        system.clean("um hello there".into()).unwrap();
        let desktop = "hello full stop";
        let instructions = hushpen_core::llm_prompt::cleanup_system_keeping(&["Zorvath".into()]);
        let result = system
            .clean_with_instructions(desktop.into(), instructions.clone())
            .unwrap();
        assert_eq!(result.text, desktop);
        let controls = Controls::default().line();
        system
            .clean_with_instructions(desktop.into(), controls.clone())
            .unwrap();
        assert_eq!(
            *crate::lock(&seen),
            [
                ("Hello there.".into(), CLEANUP_SYSTEM.into()),
                (desktop.into(), instructions),
                (desktop.into(), format!("{CLEANUP_SYSTEM}\n{controls}")),
            ]
        );
        assert!(
            system
                .clean_with_instructions(desktop.into(), "x".repeat(1024 * 1024 + 1))
                .is_err()
        );
        assert_eq!(crate::lock(&seen).len(), 3);
    }

    #[test]
    fn hosted_cleanup_keeps_the_desktop_text_when_output_fails_its_guard() {
        let system = SystemCleanup::new(Arc::new(System(true, Ok("I cannot help.".into()))));
        let result = system
            .clean_with_instructions(
                "hello full stop".into(),
                "Preserve spoken punctuation".into(),
            )
            .unwrap();
        assert_eq!(
            (result.text.as_str(), result.outcome.as_str()),
            ("hello full stop", "guard_rejected")
        );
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
        };
        for prompt in [
            "Write like a pirate.".to_owned(),
            "  ".into(),
            "x".repeat(4001),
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
        assert_eq!(cleanup_profiles().len(), 4);
        assert_eq!(cleanup_profiles()[1].key, "message");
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
