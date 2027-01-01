use super::ai_tests::{RULE, SPOKEN, ai_answers, pasted};
use super::testkit::*;
use super::tests::listen_for_cues;
use crate::ai_cleanup::Attempt;
use gpui_kit::TestAppContext;
use hushpen_core::dictation::{AppEvent, Cue};
use hushpen_core::insert::Chord;
use hushpen_core::llm_prompt::Tuned;
use serde_json::json;
use std::sync::Arc;

fn setup(cx: &mut TestAppContext, selected: Option<&str>) -> (Rig, Arc<FakeInserter>) {
    let rig = rig(cx, &["base"], "base");
    rig.storage
        .settings
        .set("cleanup.rules", json!(true))
        .unwrap();
    let inserter = FakeInserter::pasted_into("Target-gtk.py", Chord::CtrlV);
    *inserter.selected.lock().unwrap() = selected.map(str::to_owned);
    attach_inserter(cx, &rig, &inserter);
    (rig, inserter)
}

fn flash(cx: &mut TestAppContext, rig: &Rig) -> Option<(&'static str, String)> {
    rig.controller.read_with(cx, |c, _| {
        c.flash().map(|flash| (flash.code, flash.message.clone()))
    })
}

fn press(cx: &mut TestAppContext, rig: &Rig) {
    send_at(cx, rig, 1_000, AppEvent::CleanSelection).unwrap();
    settle(cx, rig);
}

#[gpui_kit::test]
fn the_rules_clean_the_selection_and_a_paste_replaces_it(cx: &mut TestAppContext) {
    let (rig, inserter) = setup(cx, Some(SPOKEN));
    let played = listen_for_cues(cx, &rig);

    press(cx, &rig);

    assert_eq!(pasted(&inserter), [RULE]);
    assert_eq!(*played.lock().unwrap(), vec![(Cue::Start, 0.05)]);
    assert_eq!(history_rows(&rig), 0, "a clean-up is no dictation");
    assert!(!rig.controller.read_with(cx, |c, _| c.tidying()));
}

#[gpui_kit::test]
fn the_ai_cleanup_runs_on_the_rule_text_when_it_is_on(cx: &mut TestAppContext) {
    let (rig, inserter) = setup(cx, Some(SPOKEN));
    let corrected = "I think we should meet on Wednesday at 3 PM.";
    let calls = ai_answers(cx, &rig, Attempt::Done(corrected.into()), Ok(()));

    press(cx, &rig);

    assert_eq!(calls.lock().unwrap().seen[0].0, RULE);
    assert_eq!(pasted(&inserter), [corrected]);
}

#[gpui_kit::test]
fn a_selection_is_proofread_and_never_gets_the_dictation_style(cx: &mut TestAppContext) {
    let (rig, _) = setup(cx, Some(SPOKEN));
    for (key, value) in [
        ("cleanup.profile", json!("message")),
        ("cleanup.profileEdits", json!({"message.styling": "casual"})),
    ] {
        rig.storage.settings.set(key, value).unwrap();
    }
    let calls = ai_answers(cx, &rig, Attempt::Done(RULE.into()), Ok(()));

    press(cx, &rig);

    assert_eq!(calls.lock().unwrap().profile, Some(Tuned::selection()));
}

#[gpui_kit::test]
fn only_an_english_selection_goes_to_an_english_model(cx: &mut TestAppContext) {
    for (selected, language) in [
        ("wir treffen uns morgen um drei", ""),
        ("we should meet on wednesday", "en"),
    ] {
        let (rig, _) = setup(cx, Some(selected));
        let calls = ai_answers(cx, &rig, Attempt::Done(RULE.into()), Ok(()));
        press(cx, &rig);
        let told = calls.lock().unwrap().language.clone();
        assert_eq!(told.as_deref(), Some(language), "{selected}");
    }
}

#[gpui_kit::test]
fn proofreading_a_typo_ignores_the_dictation_language(cx: &mut TestAppContext) {
    for setting in ["de", "en", "auto"] {
        let (rig, _) = setup(cx, Some("Please send me teh report before noon."));
        rig.storage
            .settings
            .set(super::LANGUAGE_SETTING, json!(setting))
            .unwrap();
        let calls = ai_answers(cx, &rig, Attempt::Done(RULE.into()), Ok(()));
        press(cx, &rig);
        assert_eq!(
            calls.lock().unwrap().language.as_deref(),
            Some("en"),
            "{setting}"
        );
    }
}

#[gpui_kit::test]
fn nothing_selected_shows_a_notice_and_pastes_nothing(cx: &mut TestAppContext) {
    let (rig, inserter) = setup(cx, None);
    let played = listen_for_cues(cx, &rig);

    press(cx, &rig);

    assert!(pasted(&inserter).is_empty());
    assert!(played.lock().unwrap().is_empty());
    assert_eq!(
        flash(cx, &rig),
        Some(("CLEAN_NO_SELECTION", "Select text first".to_owned()))
    );
}

#[gpui_kit::test]
fn a_failed_or_timed_out_cleanup_leaves_the_text_unchanged(cx: &mut TestAppContext) {
    for attempt in [Attempt::TimedOut, Attempt::Failed("LLM_CRASHED".into())] {
        let (rig, inserter) = setup(cx, Some(SPOKEN));
        ai_answers(cx, &rig, attempt, Ok(()));
        let played = listen_for_cues(cx, &rig);

        press(cx, &rig);

        assert!(pasted(&inserter).is_empty(), "the selection stays");
        assert_eq!(
            flash(cx, &rig).map(|(_, message)| message).as_deref(),
            Some("Cleanup failed. Text unchanged")
        );
        assert_eq!(
            *played.lock().unwrap(),
            vec![(Cue::Start, 0.05), (Cue::Cancel, 0.05)]
        );
    }
}

#[gpui_kit::test]
fn a_clean_selection_is_left_alone(cx: &mut TestAppContext) {
    let (rig, inserter) = setup(cx, Some(RULE));

    press(cx, &rig);

    assert!(pasted(&inserter).is_empty());
    assert_eq!(flash(cx, &rig).unwrap().1, "Already clean");
}
