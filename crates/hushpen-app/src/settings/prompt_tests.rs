//! The profiles of Cleanup and the prompt sheet in a window: a click on a row picks a profile, the
//! sheet shows what a cleanup sends for the model in use, and its changes go into that profile.

use super::{AiParts, Parts, Settings, SettingsPage};
use crate::ai_cleanup::{self, PROFILE_EDITS_SETTING, PROFILE_SETTING};
use crate::models::Models;
use crate::shell::Shell;
use crate::storage;
use crate::theme::space;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds,
    WindowOptions, point, px, size,
};
use hushpen_core::llm_prompt::{
    PROMPT_MAX_CHARS, Profile, PromptFamily, S1_MINI_SYSTEM, Styling, TRANSCRIPT_TAGS, Target,
    Tuned, cleanup_prompt,
};
use hushpen_store::data_dir::DataDir;
use serde_json::{Value, json};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

struct Rig {
    handle: AnyWindowHandle,
    settings: Entity<Settings>,
    storage: Rc<storage::Storage>,
    _tmp: tempfile::TempDir,
}

fn open(cx: &mut TestAppContext) -> Rig {
    let tmp = tempfile::tempdir().unwrap();
    let storage = Rc::new(storage::open(DataDir::open(tmp.path().join("data")).unwrap()).unwrap());
    cx.update(gpui_kit::init);
    let (handle, shell) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
                })),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Shell::new(window, cx)),
        )
        .expect("open test window")
    });
    let settings = {
        let storage = Rc::clone(&storage);
        cx.new(|cx| {
            Settings::new(
                Parts {
                    storage: Rc::clone(&storage),
                    mic: cx.new(|cx| {
                        crate::mic::Mic::new(
                            storage,
                            Arc::new(crate::controller::testkit::FakeMic {
                                start_error: Mutex::new(None),
                                starts: std::sync::atomic::AtomicUsize::new(0),
                                stops: Default::default(),
                                sink: Mutex::new(None),
                            }),
                            cx,
                        )
                    }),
                    login: None,
                    default_data_dir: None,
                    restart: None,
                },
                cx,
            )
        })
    };
    let spawn: crate::models::Spawner = Rc::new(|_| Ok(()));
    let transfer: Arc<crate::models::Transfer> = Arc::new(
        |_: &crate::net::download::Spec,
         _: &std::sync::atomic::AtomicBool,
         _: &mut dyn FnMut(crate::net::download::Progress)| {
            unreachable!("the prompt sheet downloads nothing")
        },
    );
    let models = cx.new(|cx| {
        Models::new(
            Rc::clone(&storage),
            hushpen_core::catalog::embedded(),
            crate::models::Machine::test(),
            transfer,
            spawn,
            None,
            cx,
        )
    });
    settings.update(cx, |me, cx| {
        me.attach_ai(
            AiParts {
                models,
                catalog: hushpen_core::catalog::embedded(),
                loading: Rc::new(|| false),
            },
            cx,
        );
    });
    shell.update(cx, |shell, cx| {
        shell.attach_settings(settings.clone(), cx);
        shell.open_settings(SettingsPage::Cleanup, cx);
    });
    let rig = Rig {
        handle,
        settings,
        storage,
        _tmp: tmp,
    };
    frame(cx, &rig);
    rig
}

fn frame(cx: &mut TestAppContext, rig: &Rig) {
    cx.run_until_parked();
    cx.update_window(rig.handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn click(cx: &mut TestAppContext, rig: &Rig, id: &'static str) {
    cx.update_window(rig.handle, |_, window, cx| window.click(id, cx))
        .unwrap();
    frame(cx, rig);
}

fn press(cx: &mut TestAppContext, rig: &Rig, key: &'static str) {
    cx.update_window(rig.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    frame(cx, rig);
}

fn label(cx: &mut TestAppContext, rig: &Rig, id: &'static str) -> Option<String> {
    cx.update_window(rig.handle, |_, window, _| {
        window
            .try_find(id)
            .and_then(|element| element.label().map(str::to_owned))
    })
    .unwrap()
}

fn present(cx: &mut TestAppContext, rig: &Rig, id: &'static str) -> bool {
    cx.update_window(rig.handle, |_, window, _| window.try_find(id).is_some())
        .unwrap()
}

fn profile_state(cx: &mut TestAppContext, rig: &Rig) -> Value {
    cx.update(|cx| rig.settings.read(cx).hook_state_json(cx))["profile"].clone()
}

fn set(rig: &Rig, key: &str, value: Value) {
    rig.storage.settings.set(key, value).unwrap();
}

fn type_prompt(cx: &mut TestAppContext, rig: &Rig, text: &str) {
    cx.update_window(rig.handle, |_, window, cx| {
        rig.settings
            .update(cx, |me, cx| me.type_prompt(text, window, cx))
    })
    .unwrap();
    frame(cx, rig);
}

/// The profile whose row is the chosen one, by the id of the row.
fn picked(cx: &mut TestAppContext, rig: &Rig) -> Vec<String> {
    cx.update_window(rig.handle, |_, window, _| {
        Profile::ALL
            .iter()
            .map(|profile| format!("settings.cleanup.card.{}.use", profile.key()))
            .filter(|id| window.find(id.clone()).checked() == Some(true))
            .collect()
    })
    .unwrap()
}

#[gpui_kit::test]
fn the_profile_starts_on_general_and_a_click_on_a_row_picks_another(cx: &mut TestAppContext) {
    let rig = open(cx);
    assert_eq!(picked(cx, &rig), ["settings.cleanup.card.general.use"]);
    assert_eq!(profile_state(cx, &rig)["edited"], false);

    click(cx, &rig, "settings.cleanup.card.email.use");
    assert_eq!(
        rig.storage.settings.get(PROFILE_SETTING),
        Some(json!("email"))
    );
    assert_eq!(picked(cx, &rig), ["settings.cleanup.card.email.use"]);
    assert_eq!(
        label(cx, &rig, "settings.cleanup.card.email.use").as_deref(),
        Some("Email: Complete sentences for mail")
    );
    assert_eq!(
        ai_cleanup::profile(&rig.storage),
        Tuned::built_in(Profile::Email)
    );
}

/// The fill of a row covers all of it, so a press at either end counts too, and View opens the
/// sheet without a change of the profile.
#[gpui_kit::test]
fn the_whole_row_is_the_button_and_view_is_its_own(cx: &mut TestAppContext) {
    let rig = open(cx);
    let (row, card) = cx
        .update_window(rig.handle, |_, window, _| {
            (
                window.find("settings.cleanup.card.notes.use").bounds(),
                window.find("settings.profile").bounds(),
            )
        })
        .unwrap();
    assert!((f32::from(row.size.width) - f32::from(card.size.width)).abs() <= 2.0);
    for x in [px(2.0), row.size.width - px(2.0)] {
        set(&rig, PROFILE_SETTING, json!("general"));
        cx.update_window(rig.handle, |_, window, cx| {
            window.click_at("settings.cleanup.card.notes.use", point(x, px(20.0)), cx)
        })
        .unwrap();
        frame(cx, &rig);
        assert_eq!(ai_cleanup::selected_profile(&rig.storage), Profile::Notes);
    }
    click(cx, &rig, "settings.cleanup.prompt");
    assert_eq!(profile_state(cx, &rig)["sheet"]["profile"], "notes");
    assert_eq!(ai_cleanup::selected_profile(&rig.storage), Profile::Notes);
}

#[gpui_kit::test]
fn a_custom_profile_can_be_created_edited_selected_and_removed(cx: &mut TestAppContext) {
    let rig = open(cx);
    set(&rig, "cleanup.llm.modelId", json!("qwen3.5-2b"));
    set(
        &rig,
        PROFILE_EDITS_SETTING,
        json!({"general.prompt":"Keep my original words."}),
    );
    click(cx, &rig, "settings.cleanup.card.add");
    cx.update_window(rig.handle, |_, window, cx| {
        rig.settings.update(cx, |me, cx| {
            me.type_profile_name("Meeting notes", window, cx)
        })
    })
    .unwrap();
    frame(cx, &rig);
    click(cx, &rig, "settings.cleanup.card.create");
    assert_eq!(ai_cleanup::selected_profile(&rig.storage), Profile::General);
    assert_eq!(
        ai_cleanup::profile_of(&rig.storage, Profile::Custom(1)).prompt,
        Profile::General.prompt()
    );
    click(cx, &rig, "settings.cleanup.card.custom-1.use");
    click(cx, &rig, "settings.cleanup.prompt");
    type_prompt(cx, &rig, "Group action items.");
    click(cx, &rig, "settings.cleanup.prompt.done");
    assert_eq!(
        ai_cleanup::profile(&rig.storage).prompt,
        "Group action items."
    );
    click(cx, &rig, "settings.cleanup.card.custom-1.remove");
    assert_eq!(
        ai_cleanup::selected_profile(&rig.storage),
        Profile::Custom(1)
    );
    click(cx, &rig, "settings.cleanup.card.custom-1.remove");
    assert!(!present(cx, &rig, "settings.cleanup.card.custom-1.use"));
    assert_eq!(ai_cleanup::selected_profile(&rig.storage), Profile::General);
    assert_eq!(
        ai_cleanup::profile(&rig.storage).prompt,
        "Keep my original words."
    );
}

#[gpui_kit::test]
fn auto_has_no_prompt_to_view_and_a_changed_prompt_leads_its_row(cx: &mut TestAppContext) {
    let rig = open(cx);
    set(&rig, "cleanup.llm.modelId", json!("qwen3.5-2b"));
    for profile in Profile::ALL {
        set(&rig, PROFILE_SETTING, json!(profile.key()));
        assert_eq!(ai_cleanup::selected_profile(&rig.storage), profile);
    }
    frame(cx, &rig);
    click(cx, &rig, "settings.cleanup.card.auto.use");
    assert_eq!(
        rig.storage.settings.get(PROFILE_SETTING),
        Some(json!("auto"))
    );
    assert!(!present(cx, &rig, "settings.cleanup.prompt"));

    click(cx, &rig, "settings.cleanup.card.general.use");
    click(cx, &rig, "settings.cleanup.prompt");
    assert_eq!(profile_state(cx, &rig)["sheet"]["profile"], "general");
    type_prompt(cx, &rig, "Keep my words.");
    click(cx, &rig, "settings.cleanup.prompt.done");
    assert_eq!(
        label(cx, &rig, "settings.cleanup.card.general.use").as_deref(),
        Some("General: Keep my words.")
    );
    assert_eq!(ai_cleanup::profile(&rig.storage).prompt, "Keep my words.");
}

#[gpui_kit::test]
fn an_oversized_paste_keeps_the_last_saved_prompt(cx: &mut TestAppContext) {
    let rig = open(cx);
    set(&rig, "cleanup.llm.provider", json!("endpoint"));
    frame(cx, &rig);
    click(cx, &rig, "settings.cleanup.prompt");
    let saved = "Keep terms. ".repeat(400);
    type_prompt(cx, &rig, &saved);
    assert_eq!(ai_cleanup::profile(&rig.storage).prompt, saved);
    type_prompt(cx, &rig, &"x".repeat(PROMPT_MAX_CHARS + 1));
    assert!(present(cx, &rig, "settings.cleanup.prompt.notice"));
    assert_eq!(ai_cleanup::profile(&rig.storage).prompt, saved);
}

#[gpui_kit::test]
fn online_cleanup_previews_endpoint_instructions_even_with_s1_selected(cx: &mut TestAppContext) {
    let rig = open(cx);
    set(&rig, "cleanup.llm.modelId", json!("s1-mini"));
    set(
        &rig,
        PROFILE_EDITS_SETTING,
        json!({"general.prompt": "Keep terms."}),
    );
    let mut remote = rig.storage.settings.remote();
    remote.enabled = true;
    remote.routes.cleanup = vec![hushpen_core::remote::ONLINE.into()];
    rig.storage.settings.set_remote(&remote).unwrap();
    rig.settings.read_with(cx, |me, _| {
        assert!(!me.uses_cleanup_model());
        assert!(!me.local_cleanup_allowed());
    });
    remote
        .routes
        .cleanup
        .push(hushpen_core::remote::THIS_COMPUTER.into());
    rig.storage.settings.set_remote(&remote).unwrap();
    rig.settings.read_with(cx, |me, _| {
        assert!(me.uses_cleanup_model());
        assert!(me.local_cleanup_allowed());
        assert_eq!(me.cleanup_target(), Target::Endpoint);
    });
    frame(cx, &rig);
    click(cx, &rig, "settings.cleanup.prompt");
    let state = profile_state(cx, &rig);
    assert_eq!(state["target"], "endpoint");
    assert_eq!(state["sheet"]["text"], "Keep terms.");
    assert_eq!(state["sheet"]["editable"], true);
    assert!(!present(cx, &rig, "settings.cleanup.prompt.styling"));
}

#[gpui_kit::test]
fn the_qwen_sheet_edits_the_prompt_that_is_sent_and_resets_it(cx: &mut TestAppContext) {
    let rig = open(cx);
    set(&rig, "cleanup.llm.modelId", json!("qwen3.5-2b"));
    set(&rig, PROFILE_SETTING, json!("notes"));
    frame(cx, &rig);
    assert_eq!(
        label(cx, &rig, "settings.cleanup.prompt").as_deref(),
        Some("View")
    );

    click(cx, &rig, "settings.cleanup.prompt");
    let sheet = profile_state(cx, &rig)["sheet"].clone();
    assert_eq!(sheet["target"], "qwen35");
    assert_eq!(sheet["editable"], true);
    assert_eq!(sheet["text"], Profile::Notes.prompt());
    assert_eq!(
        label(cx, &rig, "settings.cleanup.prompt.sheet.title").as_deref(),
        Some("Notes prompt")
    );
    assert_eq!(
        label(cx, &rig, "settings.cleanup.prompt.examples").as_deref(),
        Some("4 example cleanups are sent with the prompt")
    );

    type_prompt(cx, &rig, "List what I say, one item a line.");
    let tuned = ai_cleanup::profile(&rig.storage);
    assert_eq!(tuned.prompt, "List what I say, one item a line.");
    assert!(tuned.edited());
    let keep = ["Zorvath".to_owned()];
    assert!(
        cleanup_prompt(Target::Local(PromptFamily::Qwen35), &tuned, &keep)
            .system()
            .starts_with("List what I say, one item a line. These words")
    );

    type_prompt(cx, &rig, "   ");
    assert!(present(cx, &rig, "settings.cleanup.prompt.notice"));
    assert_eq!(
        ai_cleanup::profile(&rig.storage).prompt,
        Profile::Notes.prompt()
    );
    type_prompt(cx, &rig, "Mine.");

    click(cx, &rig, "settings.cleanup.prompt.reset");
    assert_eq!(
        ai_cleanup::profile(&rig.storage),
        Tuned::built_in(Profile::Notes)
    );
    assert_eq!(
        rig.storage.settings.get(PROFILE_EDITS_SETTING),
        Some(json!({}))
    );
    assert_eq!(
        profile_state(cx, &rig)["sheet"]["text"],
        Profile::Notes.prompt()
    );

    press(cx, &rig, "escape");
    assert_eq!(profile_state(cx, &rig)["sheet"], Value::Null);
}

#[gpui_kit::test]
fn the_s1_mini_sheet_shows_its_fixed_prompt_and_saves_the_trained_values(cx: &mut TestAppContext) {
    let rig = open(cx);
    set(&rig, "cleanup.llm.modelId", json!("s1-mini"));
    frame(cx, &rig);
    assert_eq!(
        label(cx, &rig, "settings.cleanup.prompt").as_deref(),
        Some("View")
    );

    click(cx, &rig, "settings.cleanup.prompt");
    let sheet = profile_state(cx, &rig)["sheet"].clone();
    assert_eq!(sheet["target"], "s1mini");
    assert_eq!(sheet["editable"], false);
    assert_eq!(sheet["text"], S1_MINI_SYSTEM);
    assert_eq!(
        sheet["control"],
        "[Styling: semi-formal] [Structure: prose] [Context: general]"
    );
    // Typing into the fixed prompt changes nothing that is sent.
    type_prompt(cx, &rig, "Write a poem.");
    assert!(!ai_cleanup::profile(&rig.storage).edited());

    click(cx, &rig, "settings.cleanup.prompt.styling");
    click(cx, &rig, "settings.cleanup.prompt.styling.option.casual");
    let tuned = ai_cleanup::profile(&rig.storage);
    assert_eq!(tuned.controls.styling, Styling::Casual);
    assert_eq!(
        label(cx, &rig, "settings.cleanup.prompt.controlLine").as_deref(),
        Some("[Styling: casual] [Structure: prose] [Context: general]")
    );
    assert_eq!(
        cleanup_prompt(Target::Local(PromptFamily::S1Mini), &tuned, &[]).job_system(),
        "[Styling: casual] [Structure: prose] [Context: general]"
    );
    assert_eq!(profile_state(cx, &rig)["edited"], true);

    click(cx, &rig, "settings.cleanup.prompt.done");
    assert_eq!(profile_state(cx, &rig)["sheet"], Value::Null);
    let mut detail = |on: bool| {
        set(&rig, "cleanup.llm.enabled", json!(on));
        frame(cx, &rig);
        label(cx, &rig, "settings.profile.help")
    };
    assert_eq!(
        detail(false).as_deref(),
        Some("Used only while AI cleanup is on.")
    );
    assert_eq!(detail(true), None);
}

#[gpui_kit::test]
fn the_endpoint_sheet_names_the_tag_rule_it_sends(cx: &mut TestAppContext) {
    let rig = open(cx);
    set(&rig, "cleanup.llm.provider", json!("endpoint"));
    frame(cx, &rig);

    click(cx, &rig, "settings.cleanup.prompt");
    assert_eq!(profile_state(cx, &rig)["sheet"]["target"], "endpoint");
    assert_eq!(
        label(cx, &rig, "settings.cleanup.prompt.format").as_deref(),
        Some(TRANSCRIPT_TAGS)
    );
    assert!(!present(cx, &rig, "settings.cleanup.prompt.examples"));
}

#[gpui_kit::test]
fn the_profiles_and_view_work_from_the_keyboard(cx: &mut TestAppContext) {
    let rig = open(cx);
    // The rows come in the order of the list: Auto, then General.
    let first = rig
        .settings
        .read_with(cx, |me, _| me.prompt.card_focus[0].clone());
    cx.update_window(rig.handle, |_, window, cx| window.focus(&first, cx))
        .unwrap();
    frame(cx, &rig);
    press(cx, &rig, "space");
    assert_eq!(ai_cleanup::selected_profile(&rig.storage), Profile::Auto);
    press(cx, &rig, "tab");
    press(cx, &rig, "enter");
    assert_eq!(ai_cleanup::selected_profile(&rig.storage), Profile::General);
    // The chosen row has View now, which is the next stop.
    press(cx, &rig, "tab");
    press(cx, &rig, "enter");
    assert_eq!(profile_state(cx, &rig)["sheet"]["profile"], "general");
}
