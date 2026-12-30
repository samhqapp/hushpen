use super::testkit::*;
use super::*;
use crate::controller::testkit::{Rig, rig, send_at, settle};
use gpui_kit::TestAppContext;
use hushpen_core::dictation::AppEvent;
use hushpen_core::meeting::{App as Call, Program};

fn zoom() -> Snapshot {
    Snapshot {
        using_mic: vec![Program {
            name: "Zoom.exe".into(),
            titles: Vec::new(),
            playing: true,
            process: 42,
        }],
        in_call: false,
    }
}

struct Fixture {
    rig: Rig,
    world: Shared,
    meetings: Entity<Meetings>,
}

impl Fixture {
    fn new(cx: &mut TestAppContext) -> Self {
        let rig = rig(cx, &["base"], "base");
        let world = world();
        let meetings = service_in(cx, &rig, &world);
        Self {
            rig,
            world,
            meetings,
        }
    }

    fn set(&self, key: &str, value: Value) {
        self.rig.storage.settings.set(key, value).unwrap();
    }

    /// Lets seconds go by with this on the computer.
    fn pass(&self, cx: &mut TestAppContext, seconds: u64, seen: &Snapshot) {
        for _ in 0..seconds {
            self.rig.now.set(self.rig.now.get() + 1_000);
            self.meetings.update(cx, |me, cx| me.look(Some(seen), cx));
            settle(cx, &self.rig);
        }
    }

    fn ask(&self, cx: &mut TestAppContext) -> Option<Ask> {
        self.meetings.read_with(cx, |me, _| me.ask())
    }

    fn answer(&self, cx: &mut TestAppContext, yes: bool) {
        let shown = self.ask(cx).expect("a prompt to answer");
        self.meetings.update(cx, |me, cx| me.answer(shown, yes, cx));
        settle(cx, &self.rig);
    }

    fn list(&self) -> Vec<Meeting> {
        store::list(&self.rig.storage.database).unwrap()
    }

    fn sounds(&self) -> usize {
        let folder = self.rig.storage.data.root().join("meetings");
        std::fs::read_dir(folder).map_or(0, |files| files.count())
    }
}

#[gpui_kit::test]
fn changing_detection_with_an_offer_open_respects_the_new_settings(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.pass(cx, 6, &zoom());
    assert_eq!(fixture.ask(cx), Some(Ask::Record(Call::Zoom)));
    fixture.set(MODE_SETTING, json!("off"));
    fixture.pass(cx, 1, &zoom());
    assert_eq!(fixture.ask(cx), None);
    fixture.set(IGNORED_SETTING, json!({"zoom": true}));
    fixture.set(MODE_SETTING, json!("ask"));
    fixture.meetings.update(cx, |me, cx| {
        me.look(None, cx);
        assert!(me.looking.load(Ordering::Relaxed));
    });
    let mut calls = zoom();
    calls.using_mic.push(Program {
        name: "com.apple.FaceTime".into(),
        playing: true,
        ..Program::default()
    });
    fixture.pass(cx, 6, &calls);
    assert_eq!(fixture.ask(cx), Some(Ask::Record(Call::FaceTime)));
    fixture.answer(cx, false);
    fixture.pass(cx, 160, &Snapshot::default());
    fixture.pass(cx, 10, &calls);
    assert_eq!(fixture.ask(cx), None);
    assert!(fixture.world.lock().unwrap().asked.is_empty());
}

#[gpui_kit::test]
fn a_pending_offer_checks_settings_before_the_next_probe(cx: &mut TestAppContext) {
    for (key, value) in [
        (MODE_SETTING, json!("off")),
        (IGNORED_SETTING, json!({"zoom": true})),
    ] {
        for tray in [false, true] {
            let fixture = Fixture::new(cx);
            fixture.pass(cx, 6, &zoom());
            assert_eq!(fixture.ask(cx), Some(Ask::Record(Call::Zoom)));
            fixture.set(key, value.clone());
            if tray {
                fixture.meetings.update(cx, |me, cx| me.toggle(cx));
            } else {
                fixture.answer(cx, true);
            }
            assert_eq!(fixture.ask(cx), None);
            assert_eq!(fixture.meetings.read_with(cx, |me, _| me.open_call()), None);
            assert!(fixture.list().is_empty());
        }
    }
}

#[gpui_kit::test]
fn a_second_click_on_record_cannot_stop_a_call(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.pass(cx, 6, &zoom());
    let offer = fixture.ask(cx).unwrap();
    fixture.answer(cx, true);
    fixture
        .meetings
        .update(cx, |me, cx| me.answer(offer, true, cx));
    let stop = fixture.ask(cx).unwrap();
    assert!(matches!(stop, Ask::Recording { .. }));
    fixture.pass(cx, 8, &zoom());
    fixture
        .meetings
        .update(cx, |me, cx| me.answer(stop, true, cx));
    assert_eq!(fixture.ask(cx), None);
}

#[gpui_kit::test]
fn restarting_during_open_keeps_the_first_recording(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.meetings.update(cx, |me, cx| {
        me.toggle(cx);
        me.toggle(cx);
        me.toggle(cx);
    });
    settle(cx, &fixture.rig);
    assert_eq!(fixture.ask(cx), None);
    assert_eq!(fixture.list().len(), 1);
    assert_eq!(fixture.list()[0].state, State::Ready);
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    settle(cx, &fixture.rig);
    assert!(matches!(fixture.ask(cx), Some(Ask::Recording { .. })));
}

#[gpui_kit::test]
fn recording_waits_for_a_manual_retry_after_a_data_move(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.set(MODE_SETTING, json!("auto"));
    fixture.rig.storage.moving.set(true);
    fixture.pass(cx, 10, &zoom());
    #[cfg(target_os = "linux")]
    fixture.answer(cx, true);
    assert!(fixture.list().is_empty());
    assert_eq!(fixture.ask(cx), None);
    fixture.rig.storage.moving.set(false);
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    settle(cx, &fixture.rig);
    assert_eq!(fixture.world.lock().unwrap().asked, [Some(42)]);
}

#[gpui_kit::test]
fn rejoining_within_the_stop_prompt_keeps_one_recording(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.pass(cx, 6, &zoom());
    fixture.answer(cx, true);
    fixture.pass(cx, 16, &Snapshot::default());
    assert_eq!(fixture.ask(cx), Some(Ask::StillRecording));
    fixture.pass(cx, 35, &zoom());
    assert!(matches!(fixture.ask(cx), Some(Ask::Recording { .. })));
    assert_eq!(fixture.world.lock().unwrap().asked, [Some(42)]);
    fixture.pass(cx, 46, &Snapshot::default());
    assert_eq!(fixture.ask(cx), None);
    assert_eq!(fixture.list()[0].state, State::Ready);
}

#[gpui_kit::test]
fn nothing_is_recorded_before_the_user_says_yes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.pass(cx, 10, &zoom());
    assert_eq!(fixture.ask(cx), Some(Ask::Record(Call::Zoom)));
    fixture.pass(cx, 60, &zoom());
    assert_eq!(fixture.ask(cx), None, "the offer goes away by itself");
    assert!(fixture.world.lock().unwrap().asked.is_empty());
    assert!(fixture.list().is_empty());
    let open = fixture.meetings.read_with(cx, |me, _| me.open_call());
    assert_eq!(open, Some(Call::Zoom), "the tray still offers it");
}

#[gpui_kit::test]
fn an_automatic_title_never_replaces_a_name_given_while_recording(cx: &mut TestAppContext) {
    for custom in [None, Some("Planning")] {
        let fixture = Fixture::new(cx);
        fixture.world.lock().unwrap().you = "The launch moved to Friday.".into();
        fixture.pass(cx, 6, &zoom());
        fixture.answer(cx, true);
        if let Some(title) = custom {
            store::rename(&fixture.rig.storage.database, &fixture.list()[0].id, title).unwrap();
        }
        fixture.answer(cx, true);
        assert_eq!(
            fixture.list()[0].title,
            custom.unwrap_or("The launch moved to Friday")
        );
    }
}

#[gpui_kit::test]
fn a_call_is_recorded_and_written_down_with_both_sides(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.pass(cx, 10, &zoom());
    fixture.answer(cx, true);
    assert_eq!(fixture.world.lock().unwrap().asked, [Some(42)]);
    let told = Ask::Recording {
        seconds: 0,
        tell: true,
    };
    assert_eq!(fixture.ask(cx), Some(told));
    fixture.pass(cx, 65, &zoom());
    let running = Ask::Recording {
        seconds: 65,
        tell: false,
    };
    assert_eq!(fixture.ask(cx), Some(running));
    assert!(fixture.meetings.read_with(cx, |me, _| me.busy()));
    assert_eq!(fixture.list()[0].state, State::Recording);

    fixture.answer(cx, true);
    assert_eq!(fixture.ask(cx), None);
    let [meeting] = &fixture.list()[..] else {
        panic!("one meeting")
    };
    assert_eq!(meeting.state, State::Ready);
    assert_eq!(
        (meeting.app.as_deref(), meeting.duration_ms),
        (Some("zoom"), 60_000)
    );
    let db = &fixture.rig.storage.database;
    let turns = store::turns(db, &meeting.id).unwrap();
    let speakers = store::speakers(db, &meeting.id).unwrap();
    if hushpen_audio::system_sound::supported() {
        let said: Vec<_> = turns.iter().map(|t| (t.speaker, t.text.as_str())).collect();
        assert_eq!(said, [(0, "Hi Ana."), (1, "Hello there.")]);
        assert_eq!(speakers[0].shown(), "You");
        assert_eq!(speakers[1].shown(), "Other person");
        assert_eq!(fixture.sounds(), 2, "no part file stays");
    }
    assert!(!fixture.meetings.read_with(cx, |me, _| me.busy()));

    // The second recording does not say it again.
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    settle(cx, &fixture.rig);
    let again = Ask::Recording {
        seconds: 0,
        tell: false,
    };
    assert_eq!(fixture.ask(cx), Some(again));
}

#[gpui_kit::test]
fn a_meeting_without_words_from_the_computer_is_not_split_into_you_and_them(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    fixture.world.lock().unwrap().them = String::new();
    for _ in 0..2 {
        fixture.meetings.update(cx, |me, cx| me.toggle(cx));
        settle(cx, &fixture.rig);
    }
    let [meeting] = &fixture.list()[..] else {
        panic!("one meeting")
    };
    let speakers = store::speakers(&fixture.rig.storage.database, &meeting.id).unwrap();
    let names: Vec<_> = speakers.iter().map(|s| s.shown()).collect();
    assert_eq!(names, ["Speaker 1"]);
}

#[test]
fn a_mac_user_who_did_not_allow_the_sound_learns_it() {
    assert_eq!(one_sided(Os::Mac, true, false), Some(NOT_ALLOWED));
    assert_eq!(one_sided(Os::Mac, true, true), None);
    assert_eq!(one_sided(Os::Linux, true, false), None, "nothing to allow");
    assert_eq!(one_sided(Os::Linux, false, false), Some(NOT_OPENED));

    let heard = Arc::new(Heard::default());
    let hear = |microphone, level| {
        heard.sink(microphone)(hushpen_audio::CaptureEvent::Level(level));
        heard.computer()
    };
    assert!(!hear(true, 0.9), "the user's own voice");
    assert!(!hear(false, 0.0), "silence");
    assert!(hear(false, 0.1));
}

#[gpui_kit::test]
fn a_call_without_the_computers_sound_says_so_and_a_room_does_not(cx: &mut TestAppContext) {
    if !hushpen_audio::system_sound::supported() {
        return;
    }
    let fixture = Fixture::new(cx);
    fixture.world.lock().unwrap().no_computer = true;
    let problem = |cx: &mut TestAppContext| {
        let meetings = &fixture.meetings;
        meetings.read_with(cx, |me, _| me.problem().map(str::to_owned))
    };
    for _ in 0..2 {
        fixture.meetings.update(cx, |me, cx| me.toggle(cx));
        settle(cx, &fixture.rig);
    }
    assert_eq!(problem(cx), None, "nobody called");

    for _ in 0..2 {
        fixture.pass(cx, 10, &zoom());
        fixture.meetings.update(cx, |me, cx| me.toggle(cx));
        settle(cx, &fixture.rig);
    }
    assert_eq!(fixture.list()[0].app.as_deref(), Some("zoom"));
    assert_eq!(problem(cx).as_deref(), Some(NOT_OPENED));
}

/// The microphone records while the computer's sound still opens, so nothing may hold a stop.
#[gpui_kit::test]
fn a_stop_or_a_quit_does_not_wait_for_the_computers_sound(cx: &mut TestAppContext) {
    for quit in [false, true] {
        let fixture = Fixture::new(cx);
        fixture.pass(cx, 10, &zoom());
        {
            let mut world = fixture.world.lock().unwrap();
            (world.hangs, world.no_computer) = (Duration::from_secs(5), true);
        }
        fixture.meetings.update(cx, |me, cx| me.toggle(cx));
        fixture.meetings.update(cx, |me, cx| match quit {
            true => me.quit(),
            false => me.toggle(cx),
        });
        // The recorder runs here, with the sound that hangs.
        let open = fixture.rig.work.borrow_mut().pop_front().unwrap();
        let started = std::time::Instant::now();
        open();
        assert!(started.elapsed() < Duration::from_secs(1), "quit: {quit}");
        settle(cx, &fixture.rig);
        if quit {
            assert_eq!(fixture.list()[0].state, State::Recording);
            let next = service_in(cx, &fixture.rig, &fixture.world);
            next.update(cx, |me, cx| me.write_next(cx));
            settle(cx, &fixture.rig);
        } else {
            // The user stopped it, so the missing side is no news.
            let problem = |me: &Meetings| me.problem().map(str::to_owned);
            assert_eq!(fixture.meetings.read_with(cx, |me, _| problem(me)), None);
        }
        let [meeting] = &fixture.list()[..] else {
            panic!("one meeting")
        };
        assert_eq!(meeting.state, State::Ready, "quit: {quit}");
        let turns = store::turns(&fixture.rig.storage.database, &meeting.id).unwrap();
        assert_eq!(turns[0].text, "Hi Ana.", "the user's side is kept");
    }
}

#[gpui_kit::test]
fn the_end_of_the_call_asks_and_then_stops_the_recording(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.pass(cx, 10, &zoom());
    fixture.answer(cx, true);
    fixture.pass(cx, 20, &zoom());
    fixture.pass(cx, 20, &Snapshot::default());
    assert_eq!(fixture.ask(cx), Some(Ask::StillRecording));
    fixture.answer(cx, false);
    assert!(matches!(fixture.ask(cx), Some(Ask::Recording { .. })));

    let fixture = Fixture::new(cx);
    fixture.pass(cx, 10, &zoom());
    fixture.answer(cx, true);
    fixture.pass(cx, 60, &Snapshot::default());
    assert_eq!(fixture.ask(cx), None);
    assert_eq!(fixture.list()[0].state, State::Ready);
}

#[gpui_kit::test]
fn automatic_recording_respects_platform_consent_and_ignored_apps(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.set(MODE_SETTING, json!("auto"));
    fixture.pass(cx, 10, &zoom());
    #[cfg(target_os = "linux")]
    {
        assert_eq!(fixture.ask(cx), Some(Ask::Record(Call::Zoom)));
        assert!(fixture.world.lock().unwrap().asked.is_empty());
        assert!(fixture.list().is_empty());
        fixture.answer(cx, true);
    }
    assert_eq!(fixture.world.lock().unwrap().asked, [Some(42)]);
    assert!(fixture.meetings.read_with(cx, |me, _| me.recording()));

    for (key, value) in [
        (MODE_SETTING, json!("off")),
        (IGNORED_SETTING, json!({"zoom": true})),
    ] {
        let fixture = Fixture::new(cx);
        fixture.set(MODE_SETTING, json!("auto"));
        fixture.set(key, value);
        fixture.pass(cx, 30, &zoom());
        assert_eq!(fixture.ask(cx), None, "{key}");
        assert!(fixture.world.lock().unwrap().asked.is_empty(), "{key}");
    }
}

#[gpui_kit::test]
fn an_offer_waits_for_the_end_of_a_dictation(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let start = fixture.rig.now.get() + 10_000;
    send_at(cx, &fixture.rig, start, AppEvent::HomeToggle).unwrap();
    fixture.pass(cx, 20, &zoom());
    assert_eq!(fixture.ask(cx), None);
    let now = fixture.rig.now.get();
    send_at(cx, &fixture.rig, now, AppEvent::Esc).unwrap();
    fixture.pass(cx, 10, &zoom());
    assert_eq!(fixture.ask(cx), Some(Ask::Record(Call::Zoom)));
}

#[gpui_kit::test]
fn a_late_open_failure_clears_the_hangup_prompt(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.pass(cx, 6, &zoom());
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    let open = fixture.rig.work.borrow_mut().pop_front().unwrap();
    fixture.pass(cx, 16, &Snapshot::default());
    assert_eq!(fixture.ask(cx), Some(Ask::StillRecording));
    fixture.world.lock().unwrap().refuse = true;
    open();
    settle(cx, &fixture.rig);
    assert!(fixture.list().is_empty());
    fixture.world.lock().unwrap().refuse = false;
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    settle(cx, &fixture.rig);
    assert!(matches!(fixture.ask(cx), Some(Ask::Recording { .. })));
}

#[gpui_kit::test]
fn a_microphone_that_does_not_open_leaves_nothing_behind(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.world.lock().unwrap().refuse = true;
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    settle(cx, &fixture.rig);
    assert_eq!(fixture.ask(cx), None);
    assert!(fixture.list().is_empty());
    assert!(!fixture.meetings.read_with(cx, |me, _| me.recording()));
    let refusal = fixture.meetings.update(cx, |me, _| me.take_refusal());
    let reason = Some("No microphone is available. Connect one and try again.");
    assert_eq!(refusal.as_deref(), reason);
    // The bar shows it once. The Notes page keeps it until a recording starts.
    let problem = |cx: &mut TestAppContext| {
        fixture
            .meetings
            .read_with(cx, |me, _| me.problem().map(str::to_owned))
    };
    assert_eq!(problem(cx).as_deref(), reason);
    fixture.world.lock().unwrap().refuse = false;
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    settle(cx, &fixture.rig);
    assert_eq!(problem(cx), None);
}

#[gpui_kit::test]
fn a_failed_transcript_keeps_the_sound_and_can_be_tried_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.world.lock().unwrap().broken = Some("ENGINE_CRASHED");
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    settle(cx, &fixture.rig);
    fixture.meetings.update(cx, |me, cx| me.toggle(cx));
    settle(cx, &fixture.rig);
    let failed = fixture.list().remove(0);
    assert_eq!(failed.state, State::Failed);
    assert!(failed.error.is_some() && fixture.sounds() > 0);

    fixture.world.lock().unwrap().broken = None;
    let retry = |cx: &mut TestAppContext| {
        let retried = fixture
            .meetings
            .update(cx, |me, cx| me.retry(&failed.id, cx));
        settle(cx, &fixture.rig);
        retried
    };
    retry(cx).unwrap();
    assert_eq!(fixture.list()[0].state, State::Ready);
    assert!(retry(cx).is_err(), "a written meeting has nothing to retry");
}

#[gpui_kit::test]
fn a_slip_is_not_kept_and_a_delete_takes_the_sound(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let record = |cx: &mut TestAppContext| {
        for _ in 0..2 {
            fixture.meetings.update(cx, |me, cx| me.toggle(cx));
            settle(cx, &fixture.rig);
        }
    };
    fixture.world.lock().unwrap().length_ms = 900;
    record(cx);
    assert!(fixture.list().is_empty() && fixture.sounds() == 0);

    fixture.world.lock().unwrap().length_ms = 9_000;
    record(cx);
    let id = fixture.list()[0].id.clone();
    fixture
        .meetings
        .update(cx, |me, cx| me.delete(&id, cx))
        .unwrap();
    assert!(fixture.list().is_empty() && fixture.sounds() == 0);
}

#[gpui_kit::test]
fn a_recording_cut_off_by_a_crash_or_a_quit_is_written_down_at_the_next_start(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let start = |cx: &mut TestAppContext, meetings: &Entity<Meetings>| {
        meetings.update(cx, |me, cx| me.toggle(cx));
        settle(cx, &fixture.rig);
        assert_eq!(fixture.list()[0].state, State::Recording);
    };
    start(cx, &fixture.meetings);
    // As after a crash: nothing closed the files.
    let next = service_in(cx, &fixture.rig, &fixture.world);
    assert_eq!(fixture.list()[0].state, State::Waiting);
    assert_eq!(fixture.list()[0].duration_ms, 2_000);
    next.update(cx, |me, cx| me.write_next(cx));
    settle(cx, &fixture.rig);
    assert_eq!(fixture.list()[0].state, State::Ready);

    start(cx, &next);
    next.update(cx, |me, _| me.quit());
    assert_eq!(fixture.list()[0].state, State::Waiting);
    assert_eq!(fixture.list()[0].duration_ms, 60_000);
}

#[gpui_kit::test]
fn a_recording_waits_for_a_speech_model(cx: &mut TestAppContext) {
    let rig = rig(cx, &[], "base");
    let meetings = service(cx, &rig);
    for _ in 0..2 {
        meetings.update(cx, |me, cx| me.toggle(cx));
        settle(cx, &rig);
    }
    let list = store::list(&rig.storage.database).unwrap();
    assert_eq!(list[0].state, State::Waiting);
    let blocker = cx.update(|cx| meetings.read(cx).blocker(cx));
    let blocker = blocker.unwrap();
    assert!(blocker.models_link && blocker.message.contains("speech model"));
}
