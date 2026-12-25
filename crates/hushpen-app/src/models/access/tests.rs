//! A model with terms asks for a Hugging Face token, and again when the token is refused.

use super::REFUSED;
use crate::models::testkit::{self, Rig, settle};
use crate::models::*;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Mutex;

const WEIGHTS: &[u8] = b"voice weights";

/// A library with one model with terms. Each download takes the next answer.
fn rig(
    cx: &mut TestAppContext,
    answers: Vec<Result<Outcome, Failure>>,
) -> (Rig, &mut VisualTestContext) {
    // Any digest does: the stamp of the fake download has the same one.
    let sha = "a".repeat(64);
    let catalog = testkit::leak(json!({
        "whisper": [],
        "voice": [{"id": "voice", "kind": "voice", "name": "Voice", "license": "Terms",
            "languages": "english", "gated": true,
            "files": [{"file": "a.gguf", "bytes": WEIGHTS.len(), "sha256": sha,
                "url": "https://huggingface.co/test/repo/resolve/main/a.gguf"}]}],
    }));
    let answers = Mutex::new(answers.into_iter());
    let rig = testkit::rig(
        cx,
        catalog,
        Arc::new(move |spec: &Spec, _, _| {
            let answer = answers.lock().unwrap().next().expect("a planned download");
            if matches!(answer, Ok(Outcome::Done)) {
                std::fs::create_dir_all(spec.dest.parent().unwrap()).unwrap();
                std::fs::write(&spec.dest, WEIGHTS).unwrap();
                model_files::write_stamp(&spec.dest, &spec.sha256).unwrap();
            }
            answer
        }),
        |_| {},
    );
    let window = cx.add_empty_window();
    window.update(|window, cx| {
        rig.models
            .update(cx, |models, cx| models.attach_access(window, cx))
    });
    (rig, window)
}

fn download(cx: &mut VisualTestContext, rig: &Rig) {
    rig.models
        .update(cx, |models, cx| models.download("voice", cx))
        .unwrap();
    settle(cx, rig);
}

/// Types `token` and presses Save.
fn save(cx: &mut VisualTestContext, rig: &Rig, token: &str) {
    cx.update(|window, cx| {
        rig.models.update(cx, |models, cx| {
            let field = models.access.field.clone().unwrap();
            field.update(cx, |field, cx| {
                field.set_value(token.to_owned(), window, cx)
            });
            models.save_token(window, cx);
        })
    });
    settle(cx, rig);
}

fn asked(cx: &mut VisualTestContext, rig: &Rig) -> (bool, Option<String>) {
    rig.models.read_with(cx, |models, _| {
        let ask = models.access.ask.as_ref();
        (ask.is_some(), ask.and_then(|ask| ask.notice.clone()))
    })
}

fn state(cx: &mut VisualTestContext, rig: &Rig) -> ModelState {
    rig.models
        .read_with(cx, |models, _| models.all_rows()[0].state)
}

#[gpui_kit::test]
fn a_model_with_terms_downloads_once_a_token_is_saved(cx: &mut TestAppContext) {
    let (rig, cx) = rig(cx, vec![Ok(Outcome::Done)]);
    download(cx, &rig);
    assert_eq!(asked(cx, &rig), (true, None), "no request without a token");
    assert_eq!(state(cx, &rig), ModelState::NotDownloaded);

    save(cx, &rig, "two words");
    assert!(asked(cx, &rig).1.is_some(), "the sheet says what is wrong");
    assert_eq!(rig.storage.secrets.hugging_face_token(), None);

    save(cx, &rig, " hf_example ");
    assert_eq!(asked(cx, &rig), (false, None));
    assert_eq!(state(cx, &rig), ModelState::Ready);
    let saved = rig.storage.secrets.hugging_face_token();
    assert_eq!(saved.as_deref(), Some("hf_example"));
    let (shown, state) = rig.models.read_with(cx, |models, cx| {
        let field = models.access.field.as_ref().unwrap().read(cx);
        (field.value().to_string(), models.state_json().to_string())
    });
    assert_eq!(shown, "", "the sheet never shows the token again");
    assert!(!state.contains("hf_example"));
}

#[gpui_kit::test]
fn a_refused_token_opens_the_sheet_again_and_can_be_tried_again(cx: &mut TestAppContext) {
    let refused = Err(Failure {
        code: MODEL_ACCESS_NEEDED,
        detail: "403".into(),
    });
    let (rig, cx) = rig(cx, vec![refused, Ok(Outcome::Done)]);
    rig.storage
        .secrets
        .set_hugging_face_token(Some("hf_example"))
        .unwrap();
    download(cx, &rig);
    assert_eq!(asked(cx, &rig), (true, Some(REFUSED.to_owned())));
    let quiet = rig
        .models
        .read_with(cx, |models, _| models.notice().is_none());
    assert!(quiet, "the sheet says it, so no notice does");

    // The user accepted the terms meanwhile, and the saved token was right.
    save(cx, &rig, "");
    assert_eq!(asked(cx, &rig), (false, None));
    assert_eq!(state(cx, &rig), ModelState::Ready);
}
