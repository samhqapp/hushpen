//! When a call counts as started and ended, and when the app may speak up about it.

use super::{App, Program, Snapshot, app_of, plain_name};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// How long the microphone must stay in use before a call counts, when the app plays sound
    /// too. The sound check before a call and a voice message are shorter.
    pub start_ms: u64,
    /// The same when it plays nothing: nobody has joined yet, or it is no call.
    pub silent_start_ms: u64,
    /// How long it must stay unused before the call is over. A change of headset or a dropped
    /// connection comes back sooner.
    pub end_ms: u64,
    /// How long the same app stays quiet after its call ended, so a second join asks nothing.
    pub cooldown_ms: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            start_ms: 5_000,
            silent_start_ms: 15_000,
            end_ms: 15_000,
            cooldown_ms: 120_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A call is on. `ask` is false in the cooldown: the call is known, but the user is not
    /// asked again.
    Started {
        app: App,
        ask: bool,
    },
    Ended {
        app: App,
    },
}

/// Who holds the microphone in a call.
#[derive(Clone, PartialEq, Eq)]
struct Holder {
    app: App,
    /// The program, so a browser call goes on while the user looks at another tab.
    program: Option<(String, u32)>,
}

#[derive(Default)]
enum State {
    #[default]
    Quiet,
    Starting {
        holder: Holder,
        since: u64,
    },
    On {
        holder: Holder,
        /// When the call was last seen.
        seen: u64,
    },
}

#[derive(Default)]
pub struct Detector {
    timing: Timing,
    state: State,
    /// When the last call of each app ended.
    ended: Vec<(App, u64)>,
}

impl Detector {
    pub fn new(timing: Timing) -> Self {
        Self {
            timing,
            ..Self::default()
        }
    }

    /// The call that is on.
    pub fn current(&self) -> Option<App> {
        match &self.state {
            State::On { holder, .. } => Some(holder.app),
            _ => None,
        }
    }

    /// Record the process that passed the debounce, even when another instance
    /// appears first in the next snapshot.
    pub fn process(&self) -> Option<u32> {
        let State::On { holder, .. } = &self.state else {
            return None;
        };
        let (_, pid) = holder.program.as_ref()?;
        (*pid != 0).then_some(*pid)
    }

    /// Takes what the probe saw at `now` (any clock in milliseconds that does not go back).
    pub fn update(&mut self, now: u64, snapshot: &Snapshot) -> Option<Event> {
        self.update_allowed(now, snapshot, |_| true)
    }

    /// Ignored apps must not hide another call. Keep tracking a call already
    /// underway so its recording can still stop on hangup.
    pub fn update_allowed(
        &mut self,
        now: u64,
        snapshot: &Snapshot,
        allowed: impl Fn(App) -> bool,
    ) -> Option<Event> {
        match std::mem::take(&mut self.state) {
            State::Quiet => {
                if let Some(holder) = candidate(snapshot, None, allowed) {
                    self.state = State::Starting { holder, since: now };
                }
                None
            }
            State::Starting { holder, since } => {
                // The title has to say so again: until the call counts, a browser that opened a
                // recorder in the same window is not a call.
                let next = candidate(snapshot, Some(&holder), allowed)?;
                let wait = if plays(snapshot, &next) {
                    self.timing.start_ms
                } else {
                    self.timing.silent_start_ms
                };
                if next != holder {
                    self.state = State::Starting {
                        holder: next,
                        since: now,
                    };
                    None
                } else if now.saturating_sub(since) < wait {
                    self.state = State::Starting { holder, since };
                    None
                } else {
                    let app = holder.app;
                    self.state = State::On { holder, seen: now };
                    Some(Event::Started {
                        app,
                        ask: !self.cooling(app, now),
                    })
                }
            }
            State::On { holder, seen } => {
                if holds(snapshot, &holder) {
                    self.state = State::On { holder, seen: now };
                    return None;
                }
                if now.saturating_sub(seen) < self.timing.end_ms {
                    self.state = State::On { holder, seen };
                    return None;
                }
                let app = holder.app;
                self.ended.retain(|(known, _)| *known != app);
                self.ended.push((app, now));
                // The next update looks for another call, so one update gives one event.
                Some(Event::Ended { app })
            }
        }
    }

    fn cooling(&self, app: App, now: u64) -> bool {
        self.ended
            .iter()
            .any(|(known, at)| *known == app && now.saturating_sub(*at) < self.timing.cooldown_ms)
    }
}

/// Prefer two-way sound, keeping a tie stable when the probe reorders its list.
fn candidate(
    snapshot: &Snapshot,
    previous: Option<&Holder>,
    allowed: impl Fn(App) -> bool,
) -> Option<Holder> {
    let named = snapshot.using_mic.iter().filter_map(|program| {
        app_of(program).map(|app| Holder {
            app,
            program: Some((plain_name(&program.name), program.process)),
        })
    });
    let unnamed = (snapshot.in_call && allowed(App::Call)).then_some(Holder {
        app: App::Call,
        program: None,
    });
    named
        .filter(|holder| allowed(holder.app))
        .min_by_key(|holder| (!plays(snapshot, holder), Some(holder) != previous))
        .or(unnamed)
}

fn programs<'a>(
    snapshot: &'a Snapshot,
    key: &'a (String, u32),
) -> impl Iterator<Item = &'a Program> {
    // Another instance of the same browser may still be dictating after a call.
    // Probes without process ids consistently use zero.
    snapshot
        .using_mic
        .iter()
        .filter(move |program| program.process == key.1 && plain_name(&program.name) == key.0)
}

fn holds(snapshot: &Snapshot, holder: &Holder) -> bool {
    match &holder.program {
        Some(key) => programs(snapshot, key).next().is_some(),
        None => snapshot.in_call,
    }
}

/// The system only reports a call without a name once it is on, so that one is sure as well.
fn plays(snapshot: &Snapshot, holder: &Holder) -> bool {
    match &holder.program {
        Some(key) => programs(snapshot, key).any(|program| program.playing),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::program;
    use super::*;

    const TIMING: Timing = Timing {
        start_ms: 5_000,
        silent_start_ms: 15_000,
        end_ms: 15_000,
        cooldown_ms: 120_000,
    };

    fn quiet() -> Snapshot {
        Snapshot::default()
    }

    fn using(programs: &[(&str, &[&str])]) -> Snapshot {
        Snapshot {
            using_mic: programs.iter().map(|(name, t)| program(name, t)).collect(),
            in_call: false,
        }
    }

    fn zoom() -> Snapshot {
        using(&[("Zoom.exe", &[])])
    }

    /// Updates every second over `from..to` and returns the events with their times.
    fn run(detector: &mut Detector, from: u64, to: u64, snapshot: &Snapshot) -> Vec<(u64, Event)> {
        (from..to)
            .filter_map(|s| {
                let event = detector.update(s * 1000, snapshot)?;
                Some((s, event))
            })
            .collect()
    }

    fn started(app: App, ask: bool) -> Event {
        Event::Started { app, ask }
    }

    #[test]
    fn the_active_instance_wins_even_when_it_appears_second() {
        let mut detector = Detector::default();
        let mut seen = zoom();
        seen.using_mic[0].process = 1;
        seen.using_mic[0].playing = false;
        assert_eq!(run(&mut detector, 0, 3, &seen), []);
        seen.using_mic.push(Program {
            process: 2,
            ..program("Zoom.exe", &[])
        });
        assert_eq!(
            run(&mut detector, 3, 10, &seen),
            [(8, started(App::Zoom, true))]
        );
        assert_eq!(detector.process(), Some(2));
    }

    #[test]
    fn a_steady_call_starts_once_and_ends_once() {
        let mut detector = Detector::new(TIMING);
        assert_eq!(run(&mut detector, 0, 10, &quiet()), []);
        assert_eq!(
            run(&mut detector, 10, 600, &zoom()),
            [(15, started(App::Zoom, true))]
        );
        assert_eq!(detector.current(), Some(App::Zoom));
        assert_eq!(
            run(&mut detector, 600, 700, &quiet()),
            [(614, Event::Ended { app: App::Zoom })]
        );
        assert_eq!(detector.current(), None);
    }

    #[test]
    fn a_call_without_sound_from_the_others_takes_longer() {
        let mut detector = Detector::new(TIMING);
        let mut waiting = zoom();
        waiting.using_mic[0].playing = false;
        assert_eq!(
            run(&mut detector, 0, 60, &waiting),
            [(15, started(App::Zoom, true))]
        );
        let mut detector = Detector::new(TIMING);
        assert_eq!(run(&mut detector, 0, 8, &waiting), []);
        // Somebody joins.
        assert_eq!(
            run(&mut detector, 8, 60, &zoom()),
            [(8, started(App::Zoom, true))]
        );
    }

    #[test]
    fn a_short_use_of_the_microphone_is_no_call() {
        let mut detector = Detector::new(TIMING);
        for round in 0..20 {
            let at = round * 10;
            assert_eq!(run(&mut detector, at, at + 5, &zoom()), []);
            assert_eq!(run(&mut detector, at + 5, at + 10, &quiet()), []);
        }
    }

    #[test]
    fn a_gap_in_a_call_does_not_end_it() {
        let mut detector = Detector::new(TIMING);
        run(&mut detector, 0, 30, &zoom());
        for round in 1..10 {
            let at = round * 30;
            assert_eq!(run(&mut detector, at, at + 14, &quiet()), []);
            assert_eq!(run(&mut detector, at + 14, at + 30, &zoom()), []);
        }
        assert_eq!(detector.current(), Some(App::Zoom));
    }

    #[test]
    fn a_second_join_in_the_cooldown_does_not_ask_again() {
        let mut detector = Detector::new(TIMING);
        run(&mut detector, 0, 10, &zoom());
        // The call ends at 24.
        run(&mut detector, 10, 30, &quiet());
        assert_eq!(
            run(&mut detector, 30, 40, &zoom()),
            [(35, started(App::Zoom, false))]
        );
        // It ends at 54, and the next one starts after the cooldown.
        run(&mut detector, 40, 200, &quiet());
        assert_eq!(
            run(&mut detector, 200, 210, &zoom()),
            [(205, started(App::Zoom, true))]
        );
    }

    #[test]
    fn another_app_asks_inside_the_cooldown() {
        let mut detector = Detector::new(TIMING);
        run(&mut detector, 0, 10, &zoom());
        run(&mut detector, 10, 30, &quiet());
        let slack = using(&[("slack.exe", &[])]);
        assert_eq!(
            run(&mut detector, 30, 40, &slack),
            [(35, started(App::Slack, true))]
        );
    }

    #[test]
    fn a_browser_call_goes_on_while_another_tab_is_in_front() {
        let mut detector = Detector::new(TIMING);
        let meet = using(&[("chrome.exe", &["Meet - abc-defg-hij - Google Chrome"])]);
        let other_tab = using(&[("chrome.exe", &["Budget - Google Sheets"])]);
        assert_eq!(
            run(&mut detector, 0, 10, &meet),
            [(5, started(App::Meet, true))]
        );
        assert_eq!(run(&mut detector, 10, 100, &other_tab), []);
        assert_eq!(detector.current(), Some(App::Meet));
    }

    #[test]
    fn a_second_browser_cannot_supply_sound_or_keep_a_meeting_alive() {
        let mut detector = Detector::new(TIMING);
        let mut both = using(&[
            ("firefox", &["Meet - abc-defg-hij"]),
            ("firefox", &["Voice recorder"]),
        ]);
        both.using_mic[0].process = 10;
        both.using_mic[0].playing = false;
        both.using_mic[1].process = 20;
        assert_eq!(
            run(&mut detector, 0, 20, &both),
            [(15, started(App::Meet, true))]
        );
        both.using_mic.remove(0);
        assert_eq!(
            run(&mut detector, 20, 40, &both),
            [(34, Event::Ended { app: App::Meet })]
        );
    }

    #[test]
    fn a_browser_that_only_takes_dictation_never_starts() {
        let mut detector = Detector::new(TIMING);
        let search = using(&[("chrome.exe", &["Google Search - Google Chrome"])]);
        assert_eq!(run(&mut detector, 0, 100, &search), []);
    }

    #[test]
    fn one_call_at_a_time() {
        let mut detector = Detector::new(TIMING);
        run(&mut detector, 0, 10, &zoom());
        let both = using(&[("Discord.exe", &[]), ("Zoom.exe", &[])]);
        assert_eq!(run(&mut detector, 10, 50, &both), []);
        let discord = using(&[("Discord.exe", &[])]);
        assert_eq!(
            run(&mut detector, 50, 80, &discord),
            [
                (64, Event::Ended { app: App::Zoom }),
                (70, started(App::Discord, true))
            ]
        );
    }

    #[test]
    fn a_phone_that_only_knows_a_call_is_on_works_too() {
        let mut detector = Detector::new(TIMING);
        let call = Snapshot {
            in_call: true,
            ..Snapshot::default()
        };
        assert_eq!(
            run(&mut detector, 0, 10, &call),
            [(5, started(App::Call, true))]
        );
        assert_eq!(
            run(&mut detector, 10, 40, &quiet()),
            [(24, Event::Ended { app: App::Call })]
        );
    }

    /// Whatever the microphone does: starts and ends take turns, and the same app never asks
    /// twice within the cooldown.
    #[test]
    fn random_use_never_nags() {
        let mut seed = 0x1234_5678_9abc_def1_u64;
        let mut detector = Detector::new(TIMING);
        let mut on = None;
        let mut asked: Vec<(App, u64)> = Vec::new();
        let mut now = 0;
        let looks = [
            quiet(),
            zoom(),
            using(&[("slack.exe", &[])]),
            using(&[("chrome.exe", &["Meet - abc"])]),
            using(&[("obs64.exe", &[])]),
        ];
        for _ in 0..20_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let look = &looks[(seed % looks.len() as u64) as usize];
            for _ in 0..1 + (seed >> 32) % 30 {
                now += 1000;
                match detector.update(now, look) {
                    Some(Event::Started { app, ask }) => {
                        assert_eq!(on.replace(app), None);
                        if ask {
                            let last = asked.iter().rev().find(|(known, _)| *known == app);
                            if let Some((_, at)) = last {
                                assert!(now - at >= TIMING.cooldown_ms, "{app:?} at {now}");
                            }
                            asked.push((app, now));
                        }
                    }
                    Some(Event::Ended { app }) => assert_eq!(on.take(), Some(app)),
                    None => {}
                }
                assert_eq!(detector.current(), on);
            }
        }
        assert!(asked.len() > 100, "the walk must reach real calls");
    }
}
