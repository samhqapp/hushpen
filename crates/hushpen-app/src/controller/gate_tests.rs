//! What the onboarding gate lets through: no start while closed, the words of a practice
//! dictation go to onboarding and into History but into no app, and an open gate is the normal
//! pipeline.

use super::testkit::*;
use super::tests::hold_run;
use gpui_kit::TestAppContext;
use hushpen_core::dictation::{AppEvent, State};
use hushpen_core::onboarding::KeyGate;

#[gpui_kit::test]
fn agents_answer_is_private_and_does_not_capture_the_next_dictation(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    put_on_clipboard(cx, "unchanged");
    say(&rig, outcome_text("test answer", "en"));
    rig.controller.update(cx, |c, _| c.agent_start = true);
    send_at(cx, &rig, 1_000, AppEvent::FlowBarClick).unwrap();
    rig.controller.update(cx, |c, _| c.agent_start = false);
    assert_eq!(machine_state(cx, &rig), State::Listening);
    send_at(cx, &rig, 3_000, AppEvent::FlowBarClick).unwrap();
    settle(cx, &rig);
    assert_eq!(
        rig.controller
            .update(cx, |c, _| c.agent_answer.take())
            .as_deref(),
        Some("test answer")
    );
    assert_eq!(clipboard(cx).as_deref(), Some("unchanged"));
    assert_eq!(history_rows(&rig), 0);
    say(&rig, outcome_text("user words", "en"));
    hold_run(cx, &rig, 6_000);
    assert_eq!(history_rows(&rig), 1);
    assert!(rig.controller.update(cx, |c, _| c.agent_answer.is_none()));
}

/// Nobody can recover an answer, so the next request does not wait the seconds of Recover.
#[gpui_kit::test]
fn agents_stopped_ask_is_over_at_once(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    let in_flight = |cx: &mut TestAppContext| rig.controller.read_with(cx, |c, _| c.in_flight());
    rig.controller.update(cx, |c, _| c.agent_start = true);
    send_at(cx, &rig, 1_000, AppEvent::FlowBarClick).unwrap();
    rig.controller.update(cx, |c, _| c.agent_start = false);
    send_at(cx, &rig, 2_000, AppEvent::Esc).unwrap();
    assert!(!in_flight(cx));
    settle(cx, &rig);
    assert_eq!(history_rows(&rig), 0);
    // A dictation of the user still waits for Recover.
    send_at(cx, &rig, 3_000, AppEvent::HoldDown).unwrap();
    send_at(cx, &rig, 5_000, AppEvent::Esc).unwrap();
    assert!(in_flight(cx));
}

#[gpui_kit::test]
fn agents_personal_key_interrupts_ask_and_starts_user_dictation(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    rig.controller.update(cx, |c, _| c.agent_start = true);
    send_at(cx, &rig, 1000, AppEvent::FlowBarClick).unwrap();
    rig.controller.update(cx, |c, _| c.agent_start = false);
    say(&rig, outcome_text("my own dictation", "en"));
    send_at(cx, &rig, 2000, AppEvent::HoldDown).unwrap();
    assert_eq!(machine_state(cx, &rig), State::Listening);
    assert!(
        rig.controller
            .read_with(cx, |c, _| !c.agent_listening() && c.agent_answer.is_none())
    );
    send_at(cx, &rig, 4000, AppEvent::HoldUp).unwrap();
    settle(cx, &rig);
    assert_eq!(history_rows(&rig), 1);
    assert!(
        rig.controller
            .read_with(cx, |c, _| c.agent_answer.is_none())
    );
}

#[gpui_kit::test]
fn a_closed_gate_refuses_every_start_and_opens_no_microphone(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    set_gate(cx, &rig, KeyGate::Closed);

    for event in [
        AppEvent::HoldDown,
        AppEvent::HandsFreeToggle,
        AppEvent::HomeToggle,
        AppEvent::FlowBarClick,
        AppEvent::PasteLast,
    ] {
        assert!(
            send_at(cx, &rig, 1_000, event.clone()).is_err(),
            "{event:?}"
        );
    }

    assert_eq!(machine_state(cx, &rig), State::Idle);
    assert_eq!(
        rig.mic_backend
            .starts
            .load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the microphone never opened"
    );
    assert!(rig.specs.lock().unwrap().is_empty());
}

#[gpui_kit::test]
fn a_practice_dictation_goes_to_onboarding_and_into_history(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    set_gate(cx, &rig, KeyGate::Practice);
    put_on_clipboard(cx, "USER-CLIP");
    say(&rig, outcome_text("the quick brown fox", "en"));

    hold_run(cx, &rig, 1_000);

    let words = rig
        .controller
        .update(cx, |controller, _| controller.take_practice());
    assert_eq!(words.as_deref(), Some("the quick brown fox"));
    assert_eq!(
        rig.controller.update(cx, |c, _| c.take_practice()),
        None,
        "the words are handed over once"
    );
    assert_eq!(clipboard(cx).as_deref(), Some("USER-CLIP"), "no copy");
    let rows = hushpen_store::history::page(&rig.storage.database, "", None, 50)
        .unwrap()
        .rows;
    assert_eq!(rows.len(), 1, "it is saved like each other dictation");
    assert_eq!(rows[0].final_text.as_deref(), Some("the quick brown fox"));
    assert_eq!(rows[0].status, "completed");
    assert_eq!(
        rows[0].insert_outcome.as_deref(),
        Some("none"),
        "not pasted"
    );
    assert!(session_wavs(&rig).is_empty());
    assert_eq!(kept_wavs(&rig).len(), 1, "with its recording");
    assert!(
        send_at(cx, &rig, 9_000, AppEvent::PasteLast).is_err(),
        "paste last has nothing to repeat"
    );
}

#[gpui_kit::test]
fn a_practice_dictation_keeps_no_audio_when_history_keeps_none(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    rig.storage
        .settings
        .set("history.audioRetention", serde_json::json!("never"))
        .unwrap();
    set_gate(cx, &rig, KeyGate::Practice);
    say(&rig, outcome_text("the quick brown fox", "en"));

    hold_run(cx, &rig, 1_000);

    assert_eq!(history_rows(&rig), 1);
    assert!(session_wavs(&rig).is_empty());
    assert!(kept_wavs(&rig).is_empty());
}

#[gpui_kit::test]
fn a_practice_dictation_with_no_words_saves_nothing(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    set_gate(cx, &rig, KeyGate::Practice);
    say(&rig, outcome_text("", "en"));

    hold_run(cx, &rig, 1_000);

    assert_eq!(history_rows(&rig), 0);
    assert!(session_wavs(&rig).is_empty());
    assert!(kept_wavs(&rig).is_empty());
}

#[gpui_kit::test]
fn the_button_and_the_key_both_practice(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    set_gate(cx, &rig, KeyGate::Practice);
    say(&rig, outcome_text("from the button", "en"));

    send_at(cx, &rig, 1_000, AppEvent::HomeToggle).unwrap();
    send_at(cx, &rig, 4_000, AppEvent::HomeToggle).unwrap();
    settle(cx, &rig);

    let words = rig.controller.update(cx, |c, _| c.take_practice());
    assert_eq!(words.as_deref(), Some("from the button"));
}

#[gpui_kit::test]
fn an_open_gate_is_the_normal_pipeline(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    set_gate(cx, &rig, KeyGate::Closed);
    set_gate(cx, &rig, KeyGate::Open);
    say(&rig, outcome_text("normal words", "en"));

    hold_run(cx, &rig, 1_000);

    assert_eq!(rig.controller.update(cx, |c, _| c.take_practice()), None);
    assert_eq!(history_rows(&rig), 1);
    assert_eq!(clipboard(cx).as_deref(), Some("normal words"));
}
