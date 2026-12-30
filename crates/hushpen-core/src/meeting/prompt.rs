//! When the app offers to record a call, and when a recording ends.
//!
//! Linux requires a yes for each call. Other platforms also allow [`Mode::Auto`]. This is
//! a pure state machine: what happens goes in with a clock, and [`Effect`]s come out.

use super::{App, Event};

/// What to do about a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    Off,
    /// Offer to record.
    #[default]
    Ask,
    /// Record without a question on platforms that allow it.
    Auto,
}

impl Mode {
    /// The setting values, in the order the menu shows them.
    pub const KEYS: &'static [&'static str] = &["off", "ask", "auto"];

    /// An unknown value reads as the default, which never records by itself.
    pub fn from_key(key: &str) -> Self {
        match key {
            "off" => Self::Off,
            "auto" => Self::Auto,
            _ => Self::Ask,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How long an offer stays on screen.
    pub offer_ms: u64,
    /// How long the app waits for an answer before it stops a recording after the call.
    pub stop_ms: u64,
    /// How long nobody may talk before the app asks to stop.
    pub quiet_ms: u64,
    /// The same as `stop_ms`, after such a silence.
    pub quiet_stop_ms: u64,
    pub longest_ms: u64,
    /// A longer time between two updates means that the computer slept.
    pub sleep_ms: u64,
}

const MINUTE: u64 = 60_000;
const SNOOZE_MS: u64 = 10 * MINUTE;

impl Default for Limits {
    fn default() -> Self {
        Self {
            offer_ms: 12_000,
            stop_ms: 30_000,
            quiet_ms: 10 * MINUTE,
            quiet_stop_ms: MINUTE,
            longest_ms: 120 * MINUTE,
            sleep_ms: MINUTE,
        }
    }
}

/// What the app knows at an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Moment {
    /// A dictation runs. An offer waits for its end.
    pub dictating: bool,
    /// Somebody talks in the recording.
    pub speech: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Record this call, or start a recording by hand when there is none.
    Record,
    /// Not this call.
    NotNow,
    Stop,
    /// Go on after the question to stop.
    KeepOn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    User,
    CallEnded,
    Quiet,
    TooLong,
    Sleep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Offer(App),
    /// Take the offer or the question to stop off the screen.
    Withdraw,
    /// `None` is a recording started by hand outside a known call.
    Record(Option<App>),
    /// Ask whether to stop. Without an answer the recording stops at the end of the wait.
    AskStop(StopReason),
    Stop(StopReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Idle,
    /// A call is on and the offer waits for the end of a dictation.
    Waiting(App),
    Offered {
        app: App,
        since: u64,
    },
    /// The offer timed out. That is no "no": the tray still offers the recording.
    Open(App),
    Declined,
    Recording {
        app: Option<App>,
        since: u64,
        heard: u64,
    },
    Stopping {
        app: Option<App>,
        since: u64,
        reason: StopReason,
        until: u64,
    },
}

#[derive(Default)]
pub struct Prompter {
    limits: Limits,
    state: State,
    updated: Option<u64>,
    // A headset change can look like a new call. Remember an explicit refusal
    // across those gaps without saving any window or participant information.
    snoozed: std::collections::HashMap<App, u64>,
}

impl Prompter {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    pub fn recording(&self) -> bool {
        matches!(self.state, State::Recording { .. } | State::Stopping { .. })
    }

    /// The call that can still be recorded, on screen or in the tray.
    pub fn open(&self) -> Option<App> {
        match self.state {
            State::Waiting(app) | State::Open(app) | State::Offered { app, .. } => Some(app),
            _ => None,
        }
    }

    /// What the detector reported. `ignored` is true for an app the user turned off.
    pub fn call(&mut self, now: u64, event: Event, mode: Mode, ignored: bool) -> Option<Effect> {
        match (event, self.state) {
            (Event::Started { app, ask }, State::Idle) => {
                if ignored
                    || mode == Mode::Off
                    || self.snoozed.get(&app).is_some_and(|until| now < *until)
                {
                    None
                } else if mode == Mode::Auto && !cfg!(target_os = "linux") {
                    Some(self.record(now, Some(app)))
                } else if ask {
                    // The next update shows it, unless a dictation runs.
                    self.state = State::Waiting(app);
                    None
                } else {
                    self.state = State::Open(app);
                    None
                }
            }
            // The same call came back while the app asked to stop.
            (
                Event::Started { app, .. },
                State::Stopping {
                    app: known,
                    since,
                    reason: StopReason::CallEnded,
                    until,
                },
            ) if known == Some(app) && !ignored && mode != Mode::Off && now < until => {
                self.state = State::Recording {
                    app: known,
                    since,
                    heard: now,
                };
                Some(Effect::Withdraw)
            }
            (Event::Started { .. }, _) => None,
            (
                Event::Ended { app },
                State::Recording {
                    app: known, since, ..
                },
            ) if known == Some(app) => {
                let until = now + self.limits.stop_ms;
                Some(self.ask_stop(known, since, StopReason::CallEnded, until))
            }
            (
                Event::Ended { app },
                State::Stopping {
                    app: known,
                    since,
                    reason: StopReason::Quiet,
                    until,
                },
            ) if known == Some(app) => {
                // The question is already visible. Speech can cancel a quiet stop, but
                // after hangup only the user or a returning call can keep it going.
                self.ask_stop(
                    known,
                    since,
                    StopReason::CallEnded,
                    until.min(now + self.limits.stop_ms),
                );
                None
            }
            (Event::Ended { .. }, State::Recording { .. } | State::Stopping { .. }) => None,
            (Event::Ended { .. }, state) => {
                self.state = State::Idle;
                matches!(state, State::Offered { .. }).then_some(Effect::Withdraw)
            }
        }
    }

    /// What the user chose. An answer that no longer fits changes nothing.
    pub fn reply(&mut self, now: u64, reply: Reply) -> Option<Effect> {
        let dismissed = match (reply, self.state) {
            (Reply::NotNow, _) => self.open(),
            (Reply::Stop, State::Recording { app, .. } | State::Stopping { app, .. }) => app,
            _ => None,
        };
        if let Some(app) = dismissed {
            self.snoozed.insert(app, now.saturating_add(SNOOZE_MS));
        }
        match (reply, self.state) {
            (Reply::Record, State::Recording { .. }) => None,
            (
                Reply::Record | Reply::KeepOn,
                State::Stopping {
                    app, since, reason, ..
                },
            ) => {
                // Continuing after hangup is now a manual recording. There will be
                // no further Ended event to clear a declined call when it stops.
                self.state = State::Recording {
                    app: if reason == StopReason::CallEnded {
                        None
                    } else {
                        app
                    },
                    since,
                    heard: now,
                };
                Some(Effect::Withdraw)
            }
            (Reply::Record, _) => Some(self.record(now, self.open())),
            (Reply::NotNow, State::Offered { .. }) => {
                self.state = State::Declined;
                Some(Effect::Withdraw)
            }
            (Reply::NotNow, State::Waiting(_) | State::Open(_)) => {
                self.state = State::Declined;
                None
            }
            (Reply::Stop, State::Recording { .. } | State::Stopping { .. }) => {
                Some(self.stop(StopReason::User))
            }
            _ => None,
        }
    }

    /// Runs every second or so.
    pub fn update(&mut self, now: u64, moment: Moment) -> Option<Effect> {
        let last = self.updated.replace(now).unwrap_or(now);
        let slept = now.saturating_sub(last) > self.limits.sleep_ms;
        match self.state {
            State::Recording { .. } | State::Stopping { .. } if slept => {
                Some(self.stop(StopReason::Sleep))
            }
            State::Waiting(app) if !moment.dictating => {
                self.state = State::Offered { app, since: now };
                Some(Effect::Offer(app))
            }
            State::Offered { app, since } => {
                if moment.dictating {
                    // The user talks to the app now; the offer comes back after it.
                    self.state = State::Waiting(app);
                    Some(Effect::Withdraw)
                } else if now.saturating_sub(since) >= self.limits.offer_ms {
                    self.state = State::Open(app);
                    Some(Effect::Withdraw)
                } else {
                    None
                }
            }
            State::Recording { since, .. } | State::Stopping { since, .. }
                if now.saturating_sub(since) >= self.limits.longest_ms =>
            {
                Some(self.stop(StopReason::TooLong))
            }
            State::Recording { app, since, heard } => {
                let heard = if moment.speech { now } else { heard };
                self.state = State::Recording { app, since, heard };
                (now.saturating_sub(heard) >= self.limits.quiet_ms).then(|| {
                    let until = now + self.limits.quiet_stop_ms;
                    self.ask_stop(app, since, StopReason::Quiet, until)
                })
            }
            State::Stopping {
                app,
                since,
                reason,
                until,
            } => {
                if reason == StopReason::Quiet && moment.speech {
                    self.state = State::Recording {
                        app,
                        since,
                        heard: now,
                    };
                    Some(Effect::Withdraw)
                } else {
                    (now >= until).then(|| self.stop(reason))
                }
            }
            _ => None,
        }
    }

    /// The recording could not start or broke off. The call stays open in the tray.
    pub fn failed(&mut self) {
        self.state = match self.state {
            State::Stopping {
                reason: StopReason::CallEnded,
                ..
            } => State::Idle,
            State::Recording { app, .. } | State::Stopping { app, .. } => {
                app.map_or(State::Idle, State::Open)
            }
            state => state,
        };
    }

    fn record(&mut self, now: u64, app: Option<App>) -> Effect {
        // The updates can have rested until now. That was no sleep.
        self.updated = Some(now);
        self.state = State::Recording {
            app,
            since: now,
            heard: now,
        };
        Effect::Record(app)
    }

    fn ask_stop(&mut self, app: Option<App>, since: u64, reason: StopReason, until: u64) -> Effect {
        self.state = State::Stopping {
            app,
            since,
            reason,
            until,
        };
        Effect::AskStop(reason)
    }

    fn stop(&mut self, reason: StopReason) -> Effect {
        // The call itself may go on. It is not offered again.
        self.state = match (reason, self.state) {
            (StopReason::CallEnded, _)
            | (_, State::Recording { app: None, .. } | State::Stopping { app: None, .. })
            | (
                _,
                State::Stopping {
                    reason: StopReason::CallEnded,
                    ..
                },
            ) => State::Idle,
            _ => State::Declined,
        };
        Effect::Stop(reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Event = Event::Started {
        app: App::Zoom,
        ask: true,
    };
    const END: Event = Event::Ended { app: App::Zoom };

    fn idle() -> Moment {
        Moment::default()
    }

    fn talking() -> Moment {
        Moment {
            speech: true,
            ..idle()
        }
    }

    /// Updates every second and returns what came out with the second it came.
    fn run(p: &mut Prompter, from: u64, to: u64, moment: Moment) -> Vec<(u64, Effect)> {
        (from..to)
            .filter_map(|s| p.update(s * 1000, moment).map(|effect| (s, effect)))
            .collect()
    }

    fn offered() -> Prompter {
        let mut p = Prompter::default();
        assert_eq!(p.call(0, START, Mode::Ask, false), None);
        assert_eq!(p.update(0, idle()), Some(Effect::Offer(App::Zoom)));
        p
    }

    fn recording() -> Prompter {
        let mut p = offered();
        let effect = p.reply(1_000, Reply::Record);
        assert_eq!(effect, Some(Effect::Record(Some(App::Zoom))));
        p
    }

    #[test]
    fn an_offer_leaves_by_itself_and_stays_open() {
        let mut p = offered();
        assert_eq!(run(&mut p, 1, 600, idle()), [(12, Effect::Withdraw)]);
        assert_eq!(p.open(), Some(App::Zoom));
        assert!(!p.recording());
        // The tray can still start it.
        assert_eq!(
            p.reply(600_000, Reply::Record),
            Some(Effect::Record(Some(App::Zoom)))
        );
    }

    #[test]
    fn a_dismissal_survives_a_reconnect_but_only_for_that_app() {
        let mut p = offered();
        p.reply(1_000, Reply::NotNow);
        p.call(20_000, END, Mode::Ask, false);
        assert_eq!(p.call(200_000, START, Mode::Ask, false), None);
        assert_eq!(p.update(200_000, idle()), None);
        assert_eq!(p.open(), None);
        p.call(210_000, END, Mode::Ask, false);
        let other = Event::Started {
            app: App::FaceTime,
            ask: true,
        };
        p.call(220_000, other, Mode::Ask, false);
        assert_eq!(
            p.update(220_000, idle()),
            Some(Effect::Offer(App::FaceTime))
        );
        p.call(
            230_000,
            Event::Ended { app: App::FaceTime },
            Mode::Ask,
            false,
        );
        p.call(601_000, START, Mode::Ask, false);
        assert_eq!(p.update(601_000, idle()), Some(Effect::Offer(App::Zoom)));
    }

    #[test]
    fn a_no_holds_for_the_whole_call() {
        let mut p = offered();
        assert_eq!(p.reply(1_000, Reply::NotNow), Some(Effect::Withdraw));
        assert_eq!(p.open(), None);
        assert_eq!(run(&mut p, 1, 600, idle()), []);
        assert_eq!(p.call(600_000, END, Mode::Ask, false), None);
        // The next call is a new question.
        p.call(900_000, START, Mode::Ask, false);
        assert_eq!(p.open(), Some(App::Zoom));
    }

    #[test]
    fn a_dictation_is_never_interrupted() {
        let mut p = Prompter::default();
        let dictating = Moment {
            dictating: true,
            ..idle()
        };
        p.call(0, START, Mode::Ask, false);
        assert_eq!(run(&mut p, 0, 30, dictating), []);
        assert_eq!(p.update(30_000, idle()), Some(Effect::Offer(App::Zoom)));
        assert_eq!(p.update(31_000, dictating), Some(Effect::Withdraw));
        assert_eq!(p.update(32_000, idle()), Some(Effect::Offer(App::Zoom)));
    }

    #[test]
    fn off_and_ignored_apps_say_nothing() {
        for (mode, ignored) in [(Mode::Off, false), (Mode::Ask, true), (Mode::Auto, true)] {
            let mut p = Prompter::default();
            assert_eq!(p.call(0, START, mode, ignored), None);
            assert_eq!(run(&mut p, 0, 60, idle()), []);
            assert_eq!(p.open(), None);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_requires_consent_even_with_a_saved_auto_setting() {
        for mode in [Mode::Ask, Mode::from_key("auto")] {
            let mut p = Prompter::default();
            assert_eq!(p.call(0, START, mode, false), None);
            assert_eq!(p.update(0, idle()), Some(Effect::Offer(App::Zoom)));
            assert!(!p.recording());
            assert_eq!(p.reply(1_000, Reply::NotNow), Some(Effect::Withdraw));
            assert_eq!(run(&mut p, 2, 60, idle()), []);
            assert!(!p.recording());

            let mut p = Prompter::default();
            assert_eq!(p.call(0, START, mode, false), None);
            assert_eq!(p.update(0, idle()), Some(Effect::Offer(App::Zoom)));
            assert_eq!(
                p.reply(1_000, Reply::Record),
                Some(Effect::Record(Some(App::Zoom)))
            );
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn only_auto_records_without_a_yes() {
        let mut p = Prompter::default();
        let effect = p.call(0, START, Mode::Auto, false);
        assert_eq!(effect, Some(Effect::Record(Some(App::Zoom))));
    }

    #[test]
    fn unknown_settings_require_consent() {
        assert_eq!(Mode::from_key("garbage"), Mode::Ask);
        assert_eq!(Mode::from_key(""), Mode::Ask);
    }

    #[test]
    fn a_second_join_is_open_without_a_question() {
        let mut p = Prompter::default();
        let again = Event::Started {
            app: App::Zoom,
            ask: false,
        };
        p.call(0, again, Mode::Ask, false);
        assert_eq!(run(&mut p, 0, 60, idle()), []);
        assert_eq!(p.open(), Some(App::Zoom));
    }

    #[test]
    fn the_end_of_the_call_asks_and_then_stops() {
        let mut p = recording();
        let effect = p.call(60_000, END, Mode::Ask, false);
        assert_eq!(effect, Some(Effect::AskStop(StopReason::CallEnded)));
        assert_eq!(
            run(&mut p, 60, 200, idle()),
            [(90, Effect::Stop(StopReason::CallEnded))]
        );
        assert!(!p.recording());
        p.call(300_000, START, Mode::Ask, false);
        assert_eq!(p.open(), Some(App::Zoom));
    }

    #[test]
    fn a_call_ending_during_the_quiet_question_still_stops() {
        for (ended, deadline) in [(610, 640), (650, 661)] {
            let mut p = recording();
            assert_eq!(
                run(&mut p, 1, ended, idle()),
                [(601, Effect::AskStop(StopReason::Quiet))]
            );
            // The stop question is already visible. Neither speech nor a new
            // countdown should extend recording past the earlier deadline.
            assert_eq!(p.call(ended * 1000, END, Mode::Ask, false), None);
            assert_eq!(
                run(&mut p, ended, 670, talking()),
                [(deadline, Effect::Stop(StopReason::CallEnded))]
            );
            assert!(!p.recording());
        }
    }

    #[test]
    fn keeping_a_recording_after_hangup_does_not_decline_the_next_call() {
        let mut p = recording();
        p.call(5_000, END, Mode::Ask, false);
        p.reply(6_000, Reply::KeepOn);
        p.reply(7_000, Reply::Stop);
        p.call(200_000, START, Mode::Ask, false);
        assert_eq!(p.update(200_000, idle()), Some(Effect::Offer(App::Zoom)));
    }

    #[test]
    fn only_an_allowed_rejoin_before_the_deadline_can_cancel_a_stop() {
        for (now, mode, ignored) in [
            (6_000, Mode::Ask, true),
            (6_000, Mode::Off, false),
            (35_000, Mode::Ask, false),
        ] {
            let mut p = recording();
            p.call(5_000, END, Mode::Ask, false);
            assert_eq!(p.call(now, START, mode, ignored), None);
            assert_eq!(
                p.update(35_000, talking()),
                Some(Effect::Stop(StopReason::CallEnded))
            );
        }
    }

    #[test]
    fn a_late_open_failure_does_not_offer_an_ended_call() {
        let mut p = recording();
        p.call(5_000, END, Mode::Ask, false);
        p.failed();
        assert_eq!(p.open(), None);
        assert!(!p.recording());
    }

    #[test]
    fn the_recording_goes_on_when_the_user_or_the_call_says_so() {
        let mut p = recording();
        run(&mut p, 1, 60, talking());
        p.call(60_000, END, Mode::Ask, false);
        assert_eq!(p.reply(61_000, Reply::KeepOn), Some(Effect::Withdraw));
        assert_eq!(run(&mut p, 62, 300, talking()), []);
        assert!(p.recording());

        let mut p = recording();
        run(&mut p, 1, 60, talking());
        p.call(60_000, END, Mode::Ask, false);
        let back = p.call(70_000, START, Mode::Ask, false);
        assert_eq!(back, Some(Effect::Withdraw));
        assert!(p.recording());
    }

    #[test]
    fn a_long_silence_asks_and_talk_takes_the_question_back() {
        let mut p = recording();
        assert_eq!(run(&mut p, 1, 300, talking()), []);
        assert_eq!(
            run(&mut p, 300, 900, idle()),
            [(899, Effect::AskStop(StopReason::Quiet))]
        );
        assert_eq!(p.update(900_000, talking()), Some(Effect::Withdraw));
        assert_eq!(
            run(&mut p, 901, 1_600, idle()),
            [
                (1_500, Effect::AskStop(StopReason::Quiet)),
                (1_560, Effect::Stop(StopReason::Quiet))
            ]
        );
    }

    #[test]
    fn a_recording_ends_at_the_limit_and_on_sleep() {
        let mut p = recording();
        assert_eq!(
            run(&mut p, 1, 7_300, talking()),
            [(7_201, Effect::Stop(StopReason::TooLong))]
        );
        // The updates rested for an hour before a recording by hand.
        let mut p = Prompter::default();
        assert_eq!(p.update(0, talking()), None);
        assert_eq!(
            p.reply(3_600_000, Reply::Record),
            Some(Effect::Record(None))
        );
        assert_eq!(p.update(3_601_000, talking()), None);
        assert!(p.recording());
        let mut p = recording();
        assert_eq!(run(&mut p, 1, 100, talking()), []);
        assert_eq!(
            p.update(500_000, talking()),
            Some(Effect::Stop(StopReason::Sleep))
        );
    }

    #[test]
    fn a_recording_by_hand_needs_no_call_and_ignores_other_calls() {
        let mut p = Prompter::default();
        assert_eq!(p.reply(0, Reply::Record), Some(Effect::Record(None)));
        assert_eq!(p.reply(1, Reply::Record), None);
        assert_eq!(p.call(1_000, START, Mode::Ask, false), None);
        assert_eq!(p.call(2_000, END, Mode::Ask, false), None);
        assert!(p.recording());
        assert_eq!(
            p.reply(3_000, Reply::Stop),
            Some(Effect::Stop(StopReason::User))
        );
        assert_eq!(p.reply(3_001, Reply::Stop), None);
    }

    #[test]
    fn a_failed_start_can_be_tried_again() {
        let mut p = recording();
        p.failed();
        assert!(!p.recording());
        assert_eq!(p.open(), Some(App::Zoom));
    }

    /// Any order of events: one thing on screen at a time, a recording only after a yes or
    /// with supported Auto, starts and stops in turns, and a declined call stays declined.
    #[test]
    fn any_order_of_events_keeps_the_promises() {
        let mut seed = 0xdead_beef_cafe_f00d_u64;
        let mut starts = 0;
        for round in 0..400 {
            let mode = [Mode::Ask, Mode::Auto, Mode::Off][round % 3];
            let automatic = cfg!(not(target_os = "linux")) && mode == Mode::Auto;
            let mut p = Prompter::default();
            let (mut shown, mut on, mut call, mut declined) = (false, false, false, false);
            let mut now = 0;
            for _ in 0..500 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                now += 500 + seed % 20_000;
                let mut yes = false;
                let effect = match (seed >> 20) % 12 {
                    0 | 1 if !call => {
                        (call, declined) = (true, false);
                        p.call(now, START, mode, false)
                    }
                    0 | 1 => {
                        (call, declined) = (false, false);
                        p.call(now, END, mode, false)
                    }
                    2 => {
                        yes = true;
                        p.reply(now, Reply::Record)
                    }
                    3 => {
                        declined |= p.open().is_some();
                        p.reply(now, Reply::NotNow)
                    }
                    4 => p.reply(now, Reply::Stop),
                    5 => p.reply(now, Reply::KeepOn),
                    n => p.update(
                        now,
                        Moment {
                            dictating: n == 6,
                            speech: n == 7,
                        },
                    ),
                };
                match effect {
                    Some(Effect::Offer(_)) => {
                        assert!(!shown && !on && call && !declined);
                        assert!(mode != Mode::Off && !automatic);
                        shown = true;
                    }
                    Some(Effect::AskStop(_)) => {
                        assert!(!shown && on);
                        shown = true;
                    }
                    Some(Effect::Withdraw) => {
                        assert!(shown);
                        shown = false;
                    }
                    Some(Effect::Record(_)) => {
                        assert!(!on && (yes || automatic));
                        (on, shown, starts) = (true, false, starts + 1);
                    }
                    Some(Effect::Stop(_)) => {
                        assert!(on);
                        (on, shown) = (false, false);
                    }
                    None => {}
                }
                assert_eq!(p.recording(), on);
            }
        }
        assert!(starts > 1_000, "{starts}");
    }
}
