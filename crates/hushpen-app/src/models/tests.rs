use super::testkit::{self, Rig, settle};
use super::*;
use gpui_kit::{AppContext, TestAppContext};
use sha2::{Digest, Sha256};

const ALPHA: &[u8] = b"alpha model bytes";
const BETA: &[u8] = b"beta model bytes!";
// Speech rows sort by size, so the fixture rows stay alpha, beta, gamma only at equal sizes.
const GAMMA: &[u8] = b"gamma model bytes";

#[test]
fn startup_replaces_retired_speech_and_removes_only_retired_files() {
    use hushpen_core::catalog::{RETIRED_SPEECH, SPEECH_DEFAULT};
    use hushpen_store::data_dir::DataDir;

    let dir = tempfile::tempdir().unwrap();
    let storage = crate::storage::open(DataDir::open(dir.path().join("data")).unwrap()).unwrap();
    let models = storage.data.whisper_models_dir();
    std::fs::create_dir_all(&models).unwrap();
    for id in RETIRED_SPEECH
        .iter()
        .copied()
        .chain(["base-q5_1", "personal-model"])
    {
        let path = models.join(format!("ggml-{id}.bin"));
        std::fs::write(&path, ALPHA).unwrap();
        model_files::write_stamp(&path, &"a".repeat(64)).unwrap();
    }
    storage.settings.set(SETTING, json!("base.en")).unwrap();
    sweep_retired_speech(&storage, hushpen_core::catalog::embedded());
    assert_eq!(storage.settings.get(SETTING), Some(json!(SPEECH_DEFAULT)));
    for id in RETIRED_SPEECH {
        let path = models.join(format!("ggml-{id}.bin"));
        assert!(!path.exists(), "{id}");
        assert!(!model_files::stamp_path(&path).exists(), "{id}");
    }
    for id in ["base-q5_1", "personal-model"] {
        let path = models.join(format!("ggml-{id}.bin"));
        assert_eq!(std::fs::read(&path).unwrap(), ALPHA);
        assert!(model_files::stamp_path(&path).exists(), "{id}");
    }
    storage.settings.set(SETTING, json!("small-q5_1")).unwrap();
    sweep_retired_speech(&storage, hushpen_core::catalog::embedded());
    assert_eq!(storage.settings.get(SETTING), Some(json!("small-q5_1")));
}

#[test]
fn startup_removes_a_retired_stamp_even_if_the_model_is_gone() {
    use hushpen_store::data_dir::DataDir;
    let dir = tempfile::tempdir().unwrap();
    let storage = crate::storage::open(DataDir::open(dir.path().join("data")).unwrap()).unwrap();
    let path = storage.data.whisper_models_dir().join("ggml-tiny.bin");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(model_files::stamp_path(&path), b"old stamp").unwrap();
    sweep_retired_speech(&storage, hushpen_core::catalog::embedded());
    assert!(!model_files::stamp_path(&path).exists());
}

#[test]
fn startup_removes_the_retired_kokoro_lexicon_and_keeps_the_model() {
    use hushpen_core::kokoro::{FILES, MODEL_ID, RETIRED_FILES};
    let dir = tempfile::tempdir().unwrap();
    let kokoro = dir.path().join(MODEL_ID);
    std::fs::create_dir_all(&kokoro).unwrap();
    for name in RETIRED_FILES.iter().chain(&FILES) {
        let path = kokoro.join(name);
        std::fs::write(&path, ALPHA).unwrap();
        model_files::write_stamp(&path, &"a".repeat(64)).unwrap();
    }
    sweep_retired_voice_files(dir.path());
    for name in RETIRED_FILES {
        assert!(!kokoro.join(name).exists(), "{name}");
        assert!(
            !model_files::stamp_path(&kokoro.join(name)).exists(),
            "{name}"
        );
    }
    for name in FILES {
        assert_eq!(std::fs::read(kokoro.join(name)).unwrap(), ALPHA, "{name}");
        assert!(
            model_files::stamp_path(&kokoro.join(name)).exists(),
            "{name}"
        );
    }
}

// Here and not in the view file, because the scan of color tokens skips the test files.
#[test]
fn the_state_word_shows_only_what_is_happening_and_the_default() {
    use super::panel::{state_word, status_text};
    use crate::theme::{Appearance, Palette};
    let palette = Palette::of(Appearance::Light);
    let word = |state, default| state_word(palette, state, default, false);
    assert_eq!(word(ModelState::NotDownloaded, false), None);
    assert_eq!(word(ModelState::NotDownloaded, true), None);
    assert_eq!(
        word(ModelState::Ready, false),
        None,
        "no word for downloaded"
    );
    assert_eq!(
        word(ModelState::Ready, true),
        Some(("Default".to_owned(), palette.label_secondary)),
        "quiet gray, not a status color"
    );
    assert_eq!(
        word(ModelState::Verifying, false),
        Some(("Checking".to_owned(), palette.label_secondary))
    );
    assert_eq!(
        word(ModelState::Downloading { done: 1, total: 4 }, false),
        Some(("25%".to_owned(), palette.label))
    );
    assert_eq!(
        word(ModelState::Failed, true),
        Some(("File damaged".to_owned(), palette.error))
    );
    assert_eq!(
        status_text(palette, ModelState::Ready, false, false),
        "Downloaded"
    );
    assert_eq!(
        status_text(palette, ModelState::NotDownloaded, true, false),
        "Not downloaded"
    );
    assert_eq!(
        status_text(palette, ModelState::Ready, true, false),
        "Default"
    );
}

fn content(id: &str) -> &'static [u8] {
    match id {
        "alpha" => ALPHA,
        "beta" => BETA,
        _ => GAMMA,
    }
}

fn catalog() -> &'static Catalog {
    let entry = |id: &str| {
        json!({
            "id": id,
            "name": id.to_uppercase(),
            "file": format!("ggml-{id}.bin"),
            "bytes": content(id).len(),
            "sha256": model_files::hex(&Sha256::digest(content(id))),
            "url": format!("https://huggingface.co/test/{id}.bin"),
            "license": "MIT",
            "languages": "multilingual",
        })
    };
    testkit::leak(json!({"whisper": [entry("alpha"), entry("beta"), entry("gamma")]}))
}

fn transfer(
    run: impl Fn(&Spec, &AtomicBool, &mut dyn FnMut(Progress)) -> Result<Outcome, Failure>
    + Send
    + Sync
    + 'static,
) -> Arc<Transfer> {
    Arc::new(run)
}

#[test]
fn speech_rows_put_the_default_then_new_then_the_smallest_first() {
    let catalog = hushpen_core::catalog::embedded();
    let order = speech_order(catalog);
    assert_eq!(order[0].id, hushpen_core::catalog::SPEECH_TINY);
    // Parakeet TDT-CTC 110M, the small English pick, is marked new (owner, 2026-12-10).
    assert_eq!(order[1].id, "tdt_ctc-110m-q8_0");
    assert!(order[1].new);
    let rest: Vec<_> = order[2..].iter().map(|entry| entry.bytes()).collect();
    assert!(rest.is_sorted(), "{rest:?}");
    assert_eq!(order.len(), catalog.whisper.len());

    // Another model marked new comes right after it, even when it is the biggest.
    let mut catalog = catalog.clone();
    let biggest = order.last().unwrap().id.clone();
    catalog
        .whisper
        .iter_mut()
        .find(|entry| entry.id == biggest)
        .unwrap()
        .new = true;
    assert_eq!(speech_order(&catalog)[2].id, biggest);
}

/// Writes the model the way the real downloader ends: the file and its stamp.
fn finish_download(spec: &Spec, body: &[u8]) -> Result<Outcome, Failure> {
    std::fs::create_dir_all(spec.dest.parent().unwrap()).unwrap();
    std::fs::write(&spec.dest, body).unwrap();
    model_files::write_stamp(&spec.dest, &spec.sha256).unwrap();
    Ok(Outcome::Done)
}

fn id_of(spec: &Spec) -> &'static str {
    ["alpha", "beta", "gamma"]
        .into_iter()
        .find(|id| spec.url.contains(id))
        .unwrap()
}

fn instant() -> Arc<Transfer> {
    transfer(|spec, _, _| finish_download(spec, content(id_of(spec))))
}

#[gpui_kit::test]
fn a_downloaded_default_is_active_without_a_saved_choice(cx: &mut TestAppContext) {
    let mut catalog = catalog().clone();
    catalog.whisper[0].default = true;
    let rig = testkit::rig(cx, Box::leak(Box::new(catalog)), instant(), |storage| {
        let path = storage.data.whisper_models_dir().join("ggml-alpha.bin");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, ALPHA).unwrap();
    });
    settle(cx, &rig);
    rig.models.read_with(cx, |models, _| {
        assert_eq!(models.effective(), "alpha");
        assert_eq!(models.state_json()["models"][0]["active"], true);
    });
    rig.models
        .update(cx, |models, cx| models.delete("alpha", cx))
        .unwrap();
    assert!(!rig.file("alpha").exists());
    assert_eq!(
        rig.storage.settings.get(SETTING),
        Some(json!("")),
        "no other model to make the default"
    );
    rig.models.read_with(cx, |models, _| {
        assert_eq!(models.effective(), "alpha", "the catalog default again");
        assert!(models.usable().is_none(), "nothing to dictate with");
    });
}

/// The library with `files` already in the speech folder and `active` chosen.
fn rig(
    cx: &mut TestAppContext,
    files: &[(&str, &[u8])],
    active: Option<&str>,
    transfer: Arc<Transfer>,
) -> Rig {
    testkit::rig(cx, catalog(), transfer, |storage| {
        std::fs::create_dir_all(storage.data.whisper_models_dir()).unwrap();
        for (id, body) in files {
            let path = storage
                .data
                .whisper_models_dir()
                .join(format!("ggml-{id}.bin"));
            std::fs::write(path, body).unwrap();
        }
        if let Some(id) = active {
            storage.settings.set(SETTING, json!(id)).unwrap();
        }
    })
}

#[gpui_kit::test]
fn only_a_mac_is_called_a_mac(cx: &mut TestAppContext) {
    let rig = rig(cx, &[], None, instant());
    let here = rig
        .models
        .read_with(cx, |models, _| models.device_choices().remove(0));
    let mac = hushpen_core::os::Os::current() == hushpen_core::os::Os::Mac;
    assert_eq!(here.name.contains("Mac"), mac, "{}", here.name);
    assert_ne!(here.name, here.detail);
}

#[gpui_kit::test]
fn in_use_remembers_each_toggle(cx: &mut TestAppContext) {
    let rig = rig(cx, &[], None, instant());
    let settings = &rig.storage.settings;
    for expanded in [true, false] {
        rig.models.update(cx, Models::toggle_in_use);
        assert_eq!(
            settings.get("ui.modelsInUseExpanded"),
            Some(json!(expanded))
        );
        let restored = cx.update(|cx| in_use::InUse::new(settings, cx));
        assert_eq!(restored.expanded, expanded);
        // As at quit.
        settings.flush().unwrap();
        let reopened =
            hushpen_store::settings::SettingsStore::open(&rig.storage.data.config_dir()).unwrap();
        assert_eq!(
            reopened.get("ui.modelsInUseExpanded"),
            Some(json!(expanded))
        );
    }
}

fn state_of(cx: &mut TestAppContext, rig: &Rig, id: &str) -> ModelState {
    rig.models.read_with(cx, |models, _| {
        models.rows()[models.index_of(id).unwrap()].state
    })
}

fn notice_code(cx: &mut TestAppContext, rig: &Rig) -> Option<&'static str> {
    rig.models
        .read_with(cx, |models, _| models.notice().map(|notice| notice.code))
}

fn active(cx: &mut TestAppContext, rig: &Rig) -> String {
    rig.models.read_with(cx, |models, _| models.active())
}

fn act<T>(
    cx: &mut TestAppContext,
    rig: &Rig,
    run: impl FnOnce(&mut Models, &mut Context<Models>) -> T,
) -> T {
    rig.models.update(cx, run)
}

fn progress(cx: &mut TestAppContext, rig: &Rig, id: &str, job: u64, done: u64, total: u64) {
    let event = ModelEvent::Progress {
        id: id.to_owned(),
        job,
        step: Progress::Bytes { done, total },
    };
    act(cx, rig, |models, cx| models.handle(event, cx));
}

#[gpui_kit::test]
fn the_view_lists_the_catalog_and_marks_a_present_verified_model(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("alpha", ALPHA)], Some("alpha"), instant());
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::Verifying);
    settle(cx, &rig);
    let state = rig.models.read_with(cx, |models, _| models.state_json());
    let listed: Vec<_> = state["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| {
            (
                model["id"].as_str().unwrap(),
                model["state"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("alpha", "ready"),
            ("beta", "not_downloaded"),
            ("gamma", "not_downloaded")
        ]
    );
    assert_eq!(state["active"], "alpha");
    assert_eq!(state["models"][0]["active"], true);
    assert_eq!(state["models"][1]["active"], false);
}

#[gpui_kit::test]
fn a_file_without_a_stamp_is_hashed_and_then_stamped(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("alpha", ALPHA)], None, instant());
    settle(cx, &rig);
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::Ready);
    let stamp = model_files::read_stamp(&rig.file("alpha")).expect("a stamp");
    assert_eq!(stamp.hash, model_files::hex(&Sha256::digest(ALPHA)));
}

#[gpui_kit::test]
fn a_stamped_file_is_ready_without_hashing(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("alpha", ALPHA)], None, instant());
    settle(cx, &rig);
    let again = cx.new(|cx| {
        Models::new(
            Rc::clone(&rig.storage),
            catalog(),
            Machine::test(),
            instant(),
            Rc::new(|_| panic!("a stamped file needs no worker")),
            None,
            cx,
        )
    });
    let state = again.read_with(cx, |models, _| models.rows()[0].state);
    assert_eq!(state, ModelState::Ready);
}

#[gpui_kit::test]
fn a_changed_file_fails_the_check_and_cannot_be_selected(cx: &mut TestAppContext) {
    let mut changed = BETA.to_vec();
    changed[3] ^= 0xff;
    let rig = rig(
        cx,
        &[("alpha", ALPHA), ("beta", &changed)],
        Some("alpha"),
        instant(),
    );
    settle(cx, &rig);
    assert_eq!(state_of(cx, &rig, "beta"), ModelState::Failed);

    let refused = act(cx, &rig, |models, cx| models.select("beta", cx));
    assert!(refused.unwrap_err().contains(MODEL_HASH_MISMATCH));
    assert_eq!(notice_code(cx, &rig), Some(MODEL_HASH_MISMATCH));
    assert_eq!(active(cx, &rig), "alpha");
    assert!(model_files::read_stamp(&rig.file("beta")).is_none());
}

#[gpui_kit::test]
fn a_file_of_the_wrong_size_is_failed_without_hashing(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("beta", b"short")], None, instant());
    assert_eq!(state_of(cx, &rig, "beta"), ModelState::Failed);
    assert!(rig.work.borrow().is_empty());
}

#[gpui_kit::test]
fn a_failed_row_puts_its_full_explanation_in_the_view_notice(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("beta", b"short")], None, instant());
    let (notice, detail) = rig.models.read_with(cx, |models, _| {
        let row = &models.rows()[models.index_of("beta").unwrap()];
        (models.notice().cloned(), failure_text(&row.entry))
    });
    let notice = notice.expect("a failed row sets the notice");
    assert_eq!(notice.code, MODEL_HASH_MISMATCH);
    assert_eq!(notice.message, detail);
    assert!(
        detail.len() > 100,
        "the row detail is long enough to need truncating"
    );
}

#[gpui_kit::test]
fn a_file_that_fails_the_hash_check_sets_the_notice_too(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("beta", b"wrong bytes ok!")], None, instant());
    settle(cx, &rig);
    assert_eq!(state_of(cx, &rig, "beta"), ModelState::Failed);
    assert_eq!(notice_code(cx, &rig), Some(MODEL_HASH_MISMATCH));
}

#[gpui_kit::test]
fn a_failed_model_can_be_downloaded_again(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("beta", b"short")], None, instant());
    act(cx, &rig, |models, cx| models.download("beta", cx)).unwrap();
    settle(cx, &rig);
    assert_eq!(state_of(cx, &rig, "beta"), ModelState::Ready);
    assert_eq!(std::fs::read(rig.file("beta")).unwrap(), BETA);
}

#[gpui_kit::test]
fn a_download_reports_progress_and_ends_ready(cx: &mut TestAppContext) {
    let rig = rig(cx, &[], None, instant());
    act(cx, &rig, |models, cx| models.download("gamma", cx)).unwrap();
    assert_eq!(
        state_of(cx, &rig, "gamma"),
        ModelState::Downloading {
            done: 0,
            total: GAMMA.len() as u64
        }
    );

    progress(cx, &rig, "gamma", 1, 5, 10);
    assert_eq!(
        state_of(cx, &rig, "gamma"),
        ModelState::Downloading { done: 5, total: 10 }
    );
    let state = rig.models.read_with(cx, |models, _| models.state_json());
    assert_eq!(state["models"][2]["state"], "downloading");
    assert_eq!(state["models"][2]["progress"], 50);

    progress(cx, &rig, "gamma", 99, 9, 10);
    assert_eq!(
        state_of(cx, &rig, "gamma"),
        ModelState::Downloading { done: 5, total: 10 },
        "progress of another job is ignored"
    );

    settle(cx, &rig);
    assert_eq!(state_of(cx, &rig, "gamma"), ModelState::Ready);
    assert_eq!(notice_code(cx, &rig), None);
}

#[gpui_kit::test]
fn cancel_shows_not_downloaded_at_once_and_leaves_no_file(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        &[],
        None,
        transfer(|spec, cancel, progress| {
            std::fs::create_dir_all(spec.partial.parent().unwrap()).unwrap();
            std::fs::write(&spec.partial, b"half").unwrap();
            progress(Progress::Bytes { done: 4, total: 17 });
            if cancel.load(Ordering::Relaxed) {
                std::fs::remove_file(&spec.partial).unwrap();
                return Ok(Outcome::Cancelled);
            }
            finish_download(spec, ALPHA)
        }),
    );
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    act(cx, &rig, |models, cx| models.cancel("alpha", cx)).unwrap();
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::NotDownloaded);

    settle(cx, &rig);
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::NotDownloaded);
    assert!(rig.downloads().is_empty());
    assert!(!rig.file("alpha").exists());
    assert_eq!(notice_code(cx, &rig), None);
}

#[gpui_kit::test]
fn a_late_success_after_cancel_is_dropped(cx: &mut TestAppContext) {
    let rig = rig(cx, &[], None, instant());
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    act(cx, &rig, |models, cx| models.cancel("alpha", cx)).unwrap();
    settle(cx, &rig);
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::NotDownloaded);
    assert!(!rig.file("alpha").exists());
    assert!(!model_files::stamp_path(&rig.file("alpha")).exists());
    assert!(
        rig.models
            .read_with(cx, |models, _| models.cancels.is_empty())
    );
}

#[gpui_kit::test]
fn download_right_after_cancel_starts_once_the_old_worker_is_done(cx: &mut TestAppContext) {
    let starts = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&starts);
    let rig = rig(
        cx,
        &[],
        None,
        transfer(move |spec, cancel, _| {
            if cancel.load(Ordering::Relaxed) {
                return Ok(Outcome::Cancelled);
            }
            seen.store(true, Ordering::Relaxed);
            finish_download(spec, ALPHA)
        }),
    );
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    act(cx, &rig, |models, cx| models.cancel("alpha", cx)).unwrap();
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    assert_eq!(
        rig.work.borrow().len(),
        1,
        "one worker until the cancelled one ends"
    );

    settle(cx, &rig);
    assert!(starts.load(Ordering::Relaxed));
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::Ready);
}

#[gpui_kit::test]
fn a_blocked_host_shows_its_code_and_leaves_the_model_not_downloaded(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        &[],
        None,
        transfer(|_, _, _| {
            Err(Failure {
                code: MODEL_HOST_BLOCKED,
                detail: "example.com".into(),
            })
        }),
    );
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    settle(cx, &rig);
    assert_eq!(notice_code(cx, &rig), Some(MODEL_HOST_BLOCKED));
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::NotDownloaded);
    assert!(!rig.file("alpha").exists());
}

#[gpui_kit::test]
fn a_hash_mismatch_from_the_downloader_shows_its_code(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        &[],
        None,
        transfer(|_, _, _| {
            Err(Failure {
                code: MODEL_HASH_MISMATCH,
                detail: String::new(),
            })
        }),
    );
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    settle(cx, &rig);
    assert_eq!(notice_code(cx, &rig), Some(MODEL_HASH_MISMATCH));
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::NotDownloaded);
}

#[gpui_kit::test]
fn a_download_that_stops_says_so_and_can_be_retried(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        &[],
        None,
        transfer(|_, _, _| {
            Err(Failure {
                code: DOWNLOAD_FAILED,
                detail: "reset".into(),
            })
        }),
    );
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    settle(cx, &rig);
    assert_eq!(notice_code(cx, &rig), Some(DOWNLOAD_FAILED));

    // Try Again on the notice starts the same download.
    rig.models
        .update(cx, |models, cx| models.retry_download(cx));
    assert_eq!(notice_code(cx, &rig), None);
    assert!(matches!(
        state_of(cx, &rig, "alpha"),
        ModelState::Downloading { .. }
    ));
    settle(cx, &rig);
    assert_eq!(notice_code(cx, &rig), Some(DOWNLOAD_FAILED));

    rig.models
        .update(cx, |models, cx| models.dismiss_notice(cx));
    assert_eq!(notice_code(cx, &rig), None);
}

#[gpui_kit::test]
fn delete_removes_the_file_and_its_stamp(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        &[("alpha", ALPHA), ("beta", BETA)],
        Some("alpha"),
        instant(),
    );
    settle(cx, &rig);
    assert!(model_files::stamp_path(&rig.file("beta")).exists());

    act(cx, &rig, |models, cx| models.delete("beta", cx)).unwrap();
    assert_eq!(state_of(cx, &rig, "beta"), ModelState::NotDownloaded);
    assert!(!rig.file("beta").exists());
    assert!(!model_files::stamp_path(&rig.file("beta")).exists());
}

#[gpui_kit::test]
fn deleting_the_default_makes_another_downloaded_model_the_default(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        &[("alpha", ALPHA), ("gamma", GAMMA)],
        Some("alpha"),
        instant(),
    );
    settle(cx, &rig);

    act(cx, &rig, |models, cx| models.delete("alpha", cx)).unwrap();
    assert!(!rig.file("alpha").exists());
    assert!(!model_files::stamp_path(&rig.file("alpha")).exists());
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::NotDownloaded);
    assert_eq!(active(cx, &rig), "gamma", "the one still downloaded");
    assert_eq!(notice_code(cx, &rig), None);

    act(cx, &rig, |models, cx| models.delete("gamma", cx)).unwrap();
    assert_eq!(active(cx, &rig), "", "none is left to be the default");
    rig.models
        .read_with(cx, |models, _| assert!(models.usable().is_none()));
}

#[gpui_kit::test]
fn the_first_finished_download_becomes_the_default(cx: &mut TestAppContext) {
    let rig = rig(cx, &[], None, instant());
    act(cx, &rig, |models, cx| models.download("beta", cx)).unwrap();
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    assert_eq!(
        active(cx, &rig),
        "",
        "nothing is the default while both download"
    );
    settle(cx, &rig);
    assert_eq!(state_of(cx, &rig, "alpha"), ModelState::Ready);
    assert_eq!(
        active(cx, &rig),
        "beta",
        "the download that finished first, not the one after it"
    );
    let state = rig.models.read_with(cx, |models, _| models.state_json());
    assert_eq!(state["models"][1]["active"], true);
}

#[gpui_kit::test]
fn a_download_takes_the_default_only_from_a_model_that_is_gone(cx: &mut TestAppContext) {
    let kept = rig(cx, &[("alpha", ALPHA)], Some("alpha"), instant());
    settle(cx, &kept);
    act(cx, &kept, |models, cx| models.download("beta", cx)).unwrap();
    settle(cx, &kept);
    assert_eq!(active(cx, &kept), "alpha", "a downloaded default stays");

    let gone = rig(cx, &[], Some("gamma"), instant());
    act(cx, &gone, |models, cx| models.download("beta", cx)).unwrap();
    settle(cx, &gone);
    assert_eq!(active(cx, &gone), "beta", "the chosen file is not on disk");
}

#[gpui_kit::test]
fn a_busy_model_cannot_be_deleted(cx: &mut TestAppContext) {
    let rig = rig(cx, &[], None, instant());
    act(cx, &rig, |models, cx| models.download("alpha", cx)).unwrap();
    assert!(act(cx, &rig, |models, cx| models.delete("alpha", cx)).is_err());
}

#[gpui_kit::test]
fn selecting_a_ready_model_saves_it_as_the_active_one(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        &[("alpha", ALPHA), ("beta", BETA)],
        Some("alpha"),
        instant(),
    );
    settle(cx, &rig);

    act(cx, &rig, |models, cx| models.select("beta", cx)).unwrap();
    assert_eq!(active(cx, &rig), "beta");
    assert_eq!(rig.storage.settings.get(SETTING), Some(json!("beta")));
    let state = rig.models.read_with(cx, |models, _| models.state_json());
    assert_eq!(state["models"][1]["active"], true);
    assert_eq!(state["models"][0]["active"], false);
}

#[gpui_kit::test]
fn a_model_that_is_not_downloaded_cannot_be_selected(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("alpha", ALPHA)], Some("alpha"), instant());
    settle(cx, &rig);
    let refused = act(cx, &rig, |models, cx| models.select("gamma", cx));
    assert!(refused.is_err());
    assert_eq!(active(cx, &rig), "alpha");
}

#[gpui_kit::test]
fn unknown_ids_are_refused_by_every_action(cx: &mut TestAppContext) {
    let rig = rig(cx, &[], None, instant());
    assert!(act(cx, &rig, |models, cx| models.download("nope", cx)).is_err());
    assert!(act(cx, &rig, |models, cx| models.cancel("nope", cx)).is_err());
    assert!(act(cx, &rig, |models, cx| models.delete("nope", cx)).is_err());
    assert!(act(cx, &rig, |models, cx| models.select("nope", cx)).is_err());
}

#[gpui_kit::test]
fn a_ready_model_cannot_be_downloaded_again(cx: &mut TestAppContext) {
    let rig = rig(cx, &[("alpha", ALPHA)], None, instant());
    settle(cx, &rig);
    assert!(act(cx, &rig, |models, cx| models.download("alpha", cx)).is_err());
}

/// The search of the Models view: which rows a query keeps, and the field in the title row.
mod search_tests {
    use super::super::search::matches;
    use super::testkit::{self, Rig};
    use super::*;
    use crate::shell::Shell;
    use crate::theme::space;
    use crate::views::View;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AnyWindowHandle, Bounds, Point, SharedString, WindowBounds, WindowOptions, px, size,
    };

    fn sha(body: &[u8]) -> String {
        model_files::hex(&Sha256::digest(body))
    }

    /// Two speech models, a cleanup model, and a voice, each with its own words and size.
    fn library() -> &'static Catalog {
        let entry = |id: &str, kind: &str, name: &str, languages: &str, bytes: u64, text: &str| {
            json!({"id": id, "kind": kind, "name": name, "file": format!("{id}.{}", if kind == "cleanup" { "gguf" } else { "bin" }),
                "bytes": bytes, "sha256": sha(id.as_bytes()),
                "url": format!("https://huggingface.co/test/{id}.bin"),
                "license": "MIT", "languages": languages, "default": id == "base", "new": id == "large",
                "description": text, "speed": 3, "accuracy": 3, "quantization": "INT8",
                "ram_idle_bytes": 1, "ram_peak_bytes": 2, "recommended_for": "Tests",
                "source_page": "https://huggingface.co/test/repo"})
        };
        let mut voice = entry(
            "kokoro",
            "voice",
            "Kokoro",
            "english",
            0,
            "Reads text aloud.",
        );
        let object = voice.as_object_mut().unwrap();
        for key in ["file", "bytes", "sha256", "url"] {
            object.remove(key);
        }
        object.insert(
            "files".into(),
            json!([{"file": "kokoro.onnx", "bytes": 330_000_000, "sha256": sha(b"kokoro"),
                "url": "https://huggingface.co/test/kokoro.onnx"}]),
        );
        testkit::leak(json!({
            "schema": 2,
            "whisper": [
                entry("base", "speech", "Base", "multilingual", 148_000_000,
                    "Quick, for everyday dictation."),
                entry("large", "speech", "Large v3", "multilingual", 3_100_000_000,
                    "The most accurate, and slow."),
            ],
            "llm": [entry("qwen3.5-2b", "cleanup", "Qwen Tidy", "english", 1_600_000_000,
                "Fixes grammar and punctuation.")],
            "voice": [voice],
        }))
    }

    fn rig(cx: &mut TestAppContext) -> Rig {
        testkit::rig(cx, library(), instant(), |_| {})
    }

    fn shown(cx: &mut TestAppContext, rig: &Rig, query: &str) -> Vec<String> {
        rig.models.read_with(cx, |models, _| {
            models
                .all_rows()
                .iter()
                .filter(|row| matches(row, query, models.local_bytes(row)))
                .map(|row| row.entry.id.clone())
                .collect()
        })
    }

    #[gpui_kit::test]
    fn a_query_finds_a_model_by_name_description_language_or_size(cx: &mut TestAppContext) {
        let rig = rig(cx);
        assert_eq!(
            shown(cx, &rig, "").len(),
            4,
            "an empty query keeps every row"
        );
        assert_eq!(shown(cx, &rig, "  ").len(), 4);
        assert_eq!(shown(cx, &rig, "KOKO"), ["kokoro"], "name, in any case");
        assert_eq!(shown(cx, &rig, "large v3"), ["large"], "two words");
        assert_eq!(shown(cx, &rig, "accurate"), ["large"], "description");
        assert_eq!(shown(cx, &rig, "grammar"), ["qwen3.5-2b"]);
        assert_eq!(
            shown(cx, &rig, "multilingual"),
            ["base", "large"],
            "language"
        );
        assert_eq!(shown(cx, &rig, "english"), ["qwen3.5-2b", "kokoro"]);
        assert_eq!(
            shown(cx, &rig, "3.1 gb"),
            ["large"],
            "size, as the row shows it"
        );
        assert_eq!(shown(cx, &rig, "mb"), ["base", "kokoro"], "size unit");
        assert_eq!(
            shown(cx, &rig, "new"),
            ["large"],
            "the word of the New badge"
        );
        assert!(shown(cx, &rig, "zebra").is_empty());
        assert!(
            shown(cx, &rig, "kokoro zebra").is_empty(),
            "every word must match"
        );
        assert_eq!(shown(cx, &rig, "Speech to text"), ["base", "large"]);
        assert_eq!(
            shown(cx, &rig, "speech recognition"),
            ["base", "large"],
            "the old name of the section"
        );
        assert_eq!(shown(cx, &rig, "text  cleanup"), ["qwen3.5-2b"]);
        assert_eq!(
            shown(cx, &rig, "text to speech"),
            ["kokoro"],
            "the section takes the whole query"
        );
        assert_eq!(shown(cx, &rig, "voices"), ["kokoro"]);
    }

    pub(super) fn window(cx: &mut TestAppContext, rig: &Rig) -> AnyWindowHandle {
        cx.update(gpui_kit::init);
        cx.update(crate::theme::install);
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
        cx.update_window(handle, |_, window, cx| {
            rig.models
                .update(cx, |models, cx| models.attach_search(window, cx))
        })
        .unwrap();
        shell.update(cx, |shell, cx| {
            shell.attach_models(rig.models.clone(), cx);
            shell.select(View::Models, cx);
        });
        render(cx, handle);
        handle
    }

    pub(super) fn render(cx: &mut TestAppContext, handle: AnyWindowHandle) {
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
    }

    fn present(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> bool {
        let id = SharedString::from(id.to_owned());
        cx.update_window(handle, |_, window, _| window.try_find(id).is_some())
            .unwrap()
    }

    fn focused(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> bool {
        let id = SharedString::from(id.to_owned());
        cx.update_window(handle, |_, window, _| {
            window.try_find(id).and_then(|found| found.focused()) == Some(true)
        })
        .unwrap()
    }

    fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) {
        let id = SharedString::from(id.to_owned());
        cx.update_window(handle, |_, window, cx| window.click(id, cx))
            .unwrap();
        render(cx, handle);
    }

    fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
        cx.update_window(handle, |_, window, cx| window.press(key, cx))
            .unwrap();
        render(cx, handle);
    }

    fn type_text(cx: &mut TestAppContext, handle: AnyWindowHandle, text: &str) {
        cx.update_window(handle, |_, window, cx| window.input(text, cx))
            .unwrap();
        render(cx, handle);
    }

    fn rows_shown(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<usize> {
        (0..4)
            .filter(|index| present(cx, handle, &format!("models.row.{index}")))
            .collect()
    }

    /// Brings the row of the language packs, one of the last, into sight and presses its button.
    fn open_packs(cx: &mut TestAppContext, handle: AnyWindowHandle) {
        cx.update_window(handle, |_, window, cx| {
            let bottom = window.find("models.packs").bounds().bottom();
            let down = px(space::WINDOW_HEIGHT) - bottom - px(space::XL);
            let by = gpui_kit::point(px(0.0), down.min(px(0.0)));
            window.scroll("content.scroll", gpui_kit::ScrollDelta::Pixels(by), cx);
        })
        .unwrap();
        render(cx, handle);
        click(cx, handle, "models.packs");
    }

    fn query(cx: &mut TestAppContext, rig: &Rig) -> String {
        rig.models
            .read_with(cx, |models, _| models.query().to_owned())
    }

    #[gpui_kit::test]
    fn the_language_packs_share_one_row_and_a_sheet_finds_each_of_them(cx: &mut TestAppContext) {
        let rig = testkit::rig(cx, hushpen_core::catalog::embedded(), instant(), |_| {});
        let handle = window(cx, &rig);
        let packs: Vec<(usize, String)> = rig.models.read_with(cx, |data, _| {
            data.all_rows()
                .iter()
                .enumerate()
                .filter(|(_, row)| row.entry.is_tinyasr())
                .map(|(index, row)| (index, row.entry.id.clone()))
                .collect()
        });
        let shown = |cx: &mut TestAppContext, part: &str| -> Vec<usize> {
            packs
                .iter()
                .map(|pack| pack.0)
                .filter(|index| present(cx, handle, &format!("models.{part}.{index}")))
                .collect()
        };
        let english = packs.iter().find(|pack| pack.1 == "tinyasr-en").unwrap().0;
        let hindi = packs.iter().find(|pack| pack.1 == "tinyasr-hi").unwrap().0;
        assert_eq!(shown(cx, "row"), [english], "one row for all of them");

        open_packs(cx, handle);
        assert!(focused(cx, handle, "models.packs.search"));
        assert_eq!(shown(cx, "pack.row").len(), packs.len());
        type_text(cx, handle, "hindi");
        assert_eq!(shown(cx, "pack.row"), [hindi], "by language");
        press(cx, handle, "escape");
        assert_eq!(shown(cx, "pack.row").len(), packs.len(), "Esc clears first");
        type_text(cx, handle, "klingon");
        assert!(present(cx, handle, "models.packs.empty"));
        press(cx, handle, "escape");
        press(cx, handle, "escape");
        assert!(!present(cx, handle, "models.packs.sheet"));
        assert!(focused(cx, handle, "models.packs"), "back on its button");

        // A search of the page that names a language goes on in the sheet.
        rig.models
            .update(cx, |data, cx| data.set_query("hindi".into(), cx));
        render(cx, handle);
        assert_eq!(shown(cx, "row").len(), 1);
        click(cx, handle, "models.packs");
        assert_eq!(shown(cx, "pack.row"), [hindi]);
    }

    /// The dictation language picks the pack, so Use on a pack for another language changes it.
    #[gpui_kit::test]
    fn using_a_pack_moves_the_dictation_language_to_it(cx: &mut TestAppContext) {
        // A pack of one language takes that language, and one of several finds out itself.
        use_pack(cx, "tinyasr-bn", "bn", "Bengali");
        use_pack(cx, "tinyasr-hi", "auto", "Auto");
    }

    fn use_pack(cx: &mut TestAppContext, pack: &str, code: &str, name: &str) {
        let rig = testkit::rig(
            cx,
            hushpen_core::catalog::embedded(),
            instant(),
            |storage| {
                let language = serde_json::json!("en");
                storage
                    .settings
                    .set("dictation.language", language)
                    .unwrap();
            },
        );
        let handle = window(cx, &rig);
        let index = rig.models.update(cx, |data, _| {
            let index = data.index_of(pack).unwrap();
            data.rows[index].state = ModelState::Ready;
            index
        });
        open_packs(cx, handle);
        click(cx, handle, &format!("models.pack.button.{index}"));
        let (used, language, note) = rig.models.read_with(cx, |data, _| {
            let note = data.state_json()["packs"]["note"].clone();
            (data.effective(), data.language(), note)
        });
        assert_eq!(used, pack);
        assert_eq!(language, code);
        assert_eq!(note, format!("Dictation language is now {name}."));
        assert!(
            present(cx, handle, "models.packs.sheet"),
            "the sheet stays open"
        );
    }

    #[gpui_kit::test]
    fn the_search_field_sits_at_the_right_end_of_the_title_row(cx: &mut TestAppContext) {
        let rig = rig(cx);
        let handle = window(cx, &rig);
        let id = SharedString::from("models.search");
        let (field, title, benchmarks) = cx
            .update_window(handle, |_, window, _| {
                (
                    window.find(id).bounds(),
                    window.find("view.title").bounds(),
                    window.find("models.benchmarks").bounds(),
                )
            })
            .unwrap();
        assert_eq!(field.size.width, px(crate::theme::size::SEARCH_FIELD_WIDTH));
        assert_eq!(field.size.height, px(crate::theme::size::BUTTON_HEIGHT));
        assert_eq!(
            benchmarks.right(),
            px(space::WINDOW_WIDTH - space::PAGE_MARGIN),
            "Benchmarks ends at the page margin"
        );
        assert_eq!(benchmarks.left() - field.right(), px(space::SM));
        assert_eq!(field.center().y, title.center().y, "on the chrome line");
        assert_eq!(benchmarks.center().y, field.center().y);
        assert!(title.right() < field.left());
    }

    #[gpui_kit::test]
    fn typing_keeps_the_matching_rows_and_hides_empty_sections(cx: &mut TestAppContext) {
        let rig = rig(cx);
        let handle = window(cx, &rig);
        assert_eq!(rows_shown(cx, handle), [0, 1, 2, 3]);
        click(cx, handle, "models.search");
        type_text(cx, handle, "kokoro");
        assert_eq!(query(cx, &rig), "kokoro");
        assert_eq!(rows_shown(cx, handle), [3]);
        assert!(present(cx, handle, "models.heading.voice"));
        assert!(
            !present(cx, handle, "models.heading.speech"),
            "empty sections hide"
        );
        assert!(!present(cx, handle, "models.heading.cleanup"));
        assert!(!present(cx, handle, "models.search.empty"));
        let state = rig.models.read_with(cx, |models, _| models.state_json());
        assert_eq!(state["query"], "kokoro");
    }

    #[gpui_kit::test]
    fn no_match_says_so_and_clear_brings_every_row_back(cx: &mut TestAppContext) {
        let rig = rig(cx);
        let handle = window(cx, &rig);
        click(cx, handle, "models.search");
        type_text(cx, handle, "zebra");
        assert_eq!(rows_shown(cx, handle), Vec::<usize>::new());
        let message = cx
            .update_window(handle, |_, window, _| {
                window
                    .find("models.search.empty")
                    .label()
                    .map(str::to_owned)
            })
            .unwrap();
        assert_eq!(message.as_deref(), Some("No models match \"zebra\""));
        click(cx, handle, "models.search.clear");
        assert_eq!(query(cx, &rig), "");
        assert_eq!(rows_shown(cx, handle), [0, 1, 2, 3]);
        assert!(!present(cx, handle, "models.search.empty"));
    }

    #[gpui_kit::test]
    fn esc_clears_the_query_first_and_leaves_the_field_the_second_time(cx: &mut TestAppContext) {
        let rig = rig(cx);
        let handle = window(cx, &rig);
        click(cx, handle, "models.search");
        type_text(cx, handle, "large");
        assert_eq!(rows_shown(cx, handle), [1]);
        press(cx, handle, "escape");
        assert_eq!(query(cx, &rig), "");
        assert_eq!(rows_shown(cx, handle), [0, 1, 2, 3]);
        assert!(
            focused(cx, handle, "models.search"),
            "the first Esc keeps the caret"
        );
        press(cx, handle, "escape");
        assert!(
            !focused(cx, handle, "models.search"),
            "the second leaves it"
        );
    }

    #[gpui_kit::test]
    fn the_find_key_puts_the_caret_in_the_search_field(cx: &mut TestAppContext) {
        let rig = rig(cx);
        let handle = window(cx, &rig);
        assert!(!focused(cx, handle, "models.search"));
        press(
            cx,
            handle,
            if matches!(hushpen_core::os::Os::current(), hushpen_core::os::Os::Mac) {
                "cmd-f"
            } else {
                "ctrl-f"
            },
        );
        assert!(focused(cx, handle, "models.search"));
    }

    #[gpui_kit::test]
    fn other_views_have_no_models_search_field(cx: &mut TestAppContext) {
        let rig = rig(cx);
        let handle = window(cx, &rig);
        assert!(present(cx, handle, "models.search"));
        click(cx, handle, "sidebar.history");
        assert!(!present(cx, handle, "models.search"));
    }
}

/// The icon buttons of a row of the Models view.
mod button_tests {
    use super::search_tests::window;
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, Bounds, Pixels, SharedString, px};

    fn bounds(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> Bounds<Pixels> {
        let id = SharedString::from(id.to_owned());
        cx.update_window(handle, |_, window, _| window.find(id).bounds())
            .unwrap()
    }

    fn near(a: Pixels, b: Pixels) -> bool {
        (f32::from(a) - f32::from(b)).abs() < 0.01
    }

    /// The button of row `index` is `models.<part>.<index>`, ends at the row padding, and is as
    /// wide and as high as every other one.
    fn assert_slot(cx: &mut TestAppContext, handle: AnyWindowHandle, index: usize, part: &str) {
        let row = bounds(cx, handle, &format!("models.row.{index}"));
        let slot = bounds(cx, handle, &format!("models.{part}.{index}"));
        assert!(
            near(slot.size.width, px(super::super::table::SLOT_WIDTH))
                && near(slot.size.height, px(crate::theme::size::BUTTON_HEIGHT)),
            "{part}: {:?}",
            slot.size
        );
        assert!(
            near(
                slot.right(),
                row.right() - px(crate::theme::size::ROW_PADDING)
            ),
            "{part} ends at the row padding"
        );
    }

    /// Every state a row can be in, set by hand, keeps the button and the row where they are.
    #[gpui_kit::test]
    fn the_button_has_one_width_in_every_state(cx: &mut TestAppContext) {
        let rig = super::rig(cx, &[("alpha", ALPHA)], Some("alpha"), instant());
        settle(cx, &rig);
        let handle = window(cx, &rig);
        assert_slot(cx, handle, 0, "current");
        let row = bounds(cx, handle, "models.row.1");
        for (state, updating, part) in [
            (ModelState::NotDownloaded, false, "download"),
            (
                ModelState::Downloading { done: 0, total: 0 },
                false,
                "cancel",
            ),
            (
                ModelState::Downloading { done: 1, total: 1 },
                true,
                "cancel",
            ),
            (ModelState::Verifying, false, "busy"),
            (ModelState::Failed, false, "download"),
            (ModelState::Ready, false, "select"),
        ] {
            rig.models.update(cx, |models, cx| {
                models.rows[1].state = state;
                models.rows[1].updating = updating;
                cx.notify();
            });
            super::search_tests::render(cx, handle);
            assert_slot(cx, handle, 1, part);
            assert_eq!(bounds(cx, handle, "models.row.1"), row, "{part}");
        }
    }

    /// A click on a column name sorts, a second one turns the order around, and the choice is
    /// there after a restart.
    #[gpui_kit::test]
    fn the_column_names_sort_and_the_choice_stays(cx: &mut TestAppContext) {
        let rig = testkit::rig(cx, hushpen_core::catalog::embedded(), instant(), |_| {});
        settle(cx, &rig);
        let handle = window(cx, &rig);
        // Only the cleanup table, so its column names are in sight.
        cx.update_window(handle, |_, window, cx| {
            window.click("models.search", cx);
            window.input("text cleanup", cx);
        })
        .unwrap();
        super::search_tests::render(cx, handle);
        let sort = |cx: &mut TestAppContext, column: &str| {
            let id = SharedString::from(format!("models.sort.cleanup.{column}"));
            cx.update_window(handle, |_, window, cx| window.click(id, cx))
                .unwrap();
            super::search_tests::render(cx, handle);
            shown(cx, &rig, handle, ModelKind::Cleanup)
        };
        let rising = sort(cx, "model");
        assert!(rising.len() > 1);
        assert!(rising.is_sorted_by_key(|name| name.to_lowercase()));
        let mut falling = sort(cx, "model");
        falling.reverse();
        assert_eq!(falling, rising, "turned around");
        let key = rig
            .models
            .read_with(cx, |models, _| models.state_json()["sort"].clone());
        assert_eq!(rig.storage.settings.get("ui.modelsSort"), Some(key));
        // As at quit.
        rig.storage.settings.flush().unwrap();
        let reopened =
            hushpen_store::settings::SettingsStore::open(&rig.storage.data.config_dir()).unwrap();
        assert_eq!(
            reopened.get("ui.modelsSort"),
            rig.storage.settings.get("ui.modelsSort")
        );
    }

    /// The names of the rows of `kind`, from the top of the page down.
    fn shown(
        cx: &mut TestAppContext,
        rig: &Rig,
        handle: AnyWindowHandle,
        kind: ModelKind,
    ) -> Vec<String> {
        let names: Vec<(usize, String)> = rig.models.read_with(cx, |models, _| {
            models
                .all_rows()
                .iter()
                .enumerate()
                .filter(|(_, row)| row.entry.kind == kind)
                .map(|(index, row)| (index, row.entry.name.clone()))
                .collect()
        });
        let mut rows: Vec<(f32, String)> = cx
            .update_window(handle, |_, window, _| {
                names
                    .into_iter()
                    .filter_map(|(index, name)| {
                        let row = window.try_find(format!("models.row.{index}"))?;
                        Some((f32::from(row.bounds().top()), name))
                    })
                    .collect()
            })
            .unwrap();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|row| row.1).collect()
    }

    fn press_on(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) {
        let id = SharedString::from(id.to_owned());
        cx.update_window(handle, |_, window, cx| window.click(id, cx))
            .unwrap();
        super::search_tests::render(cx, handle);
    }

    /// Each answer puts another model on top, the bar moves from the keyboard, and all three
    /// answers are there after a restart.
    #[gpui_kit::test]
    fn the_answers_order_the_speech_models_and_stay(cx: &mut TestAppContext) {
        let rig = testkit::rig(cx, hushpen_core::catalog::embedded(), instant(), |_| {});
        settle(cx, &rig);
        let handle = window(cx, &rig);
        let order = |cx: &mut TestAppContext| shown(cx, &rig, handle, ModelKind::Speech);
        let all = order(cx);
        assert_eq!(all[0], "Nemotron Labs Unified ASR 0.6B Q8");
        assert_eq!(all[8], "TinyASR English", "one row for all packs");
        assert_eq!(all.len(), 9);

        press_on(cx, handle, "models.helper.goal.accuracy");
        assert_eq!(order(cx)[0], "Whisper Large v3 Turbo Q5");

        press_on(cx, handle, "models.helper.ram.yes");
        let light = order(cx);
        assert_eq!(light[0], "Parakeet TDT-CTC 110M");
        assert_eq!(light.len(), 9, "the large ones stay in the list");

        // A press in the middle of the bar, then two arrow keys.
        press_on(cx, handle, "models.helper.talk");
        let answers = |cx: &mut TestAppContext| {
            rig.models
                .read_with(cx, |models, _| models.state_json()["helper"].clone())
        };
        assert_eq!(answers(cx)["talk"], 120);
        for (key, talk) in [("right", 180), ("left", 120), ("end", 1800), ("home", 10)] {
            cx.update_window(handle, |_, window, cx| window.press(key, cx))
                .unwrap();
            super::search_tests::render(cx, handle);
            assert_eq!(answers(cx)["talk"], talk, "{key}");
        }
        assert_eq!(
            answers(cx),
            json!({"goal": "accuracy", "save_ram": true, "talk": 10, "language": "en"})
        );
        // As at quit.
        rig.storage.settings.flush().unwrap();
        let reopened =
            hushpen_store::settings::SettingsStore::open(&rig.storage.data.config_dir()).unwrap();
        for key in ["ui.modelsGoal", "ui.modelsSaveRam", "ui.modelsTalk"] {
            assert_eq!(reopened.get(key), rig.storage.settings.get(key), "{key}");
        }
    }

    /// The language of the dictation picks the test results.
    #[gpui_kit::test]
    fn the_language_you_dictate_in_picks_the_results(cx: &mut TestAppContext) {
        let rig = testkit::rig(
            cx,
            hushpen_core::catalog::embedded(),
            instant(),
            |storage| {
                storage
                    .settings
                    .set("dictation.language", json!("de"))
                    .unwrap();
            },
        );
        settle(cx, &rig);
        let handle = window(cx, &rig);
        let german = shown(cx, &rig, handle, ModelKind::Speech);
        assert_eq!(german[0], "Cohere Transcribe 2 Nano");
        assert_eq!(german[8], "Parakeet TDT-CTC 110M", "it knows only English");
    }

    /// The waves ask for the next frame only while the bar is drawn, and never with Reduce Motion.
    #[gpui_kit::test]
    fn the_bar_flows_only_while_it_is_on_the_screen(cx: &mut TestAppContext) {
        use crate::motion::tests::Play;
        use std::time::Duration;
        let rig = testkit::rig(cx, hushpen_core::catalog::embedded(), instant(), |_| {});
        settle(cx, &rig);
        let handle = window(cx, &rig);
        let bar = rig
            .models
            .read_with(cx, |models, _| models.talk_bar.clone());
        let flows = |cx: &mut TestAppContext| bar.read_with(cx, |bar, _| bar.flows());
        let later = |cx: &mut TestAppContext| {
            cx.executor().advance_clock(Duration::from_millis(60));
            super::search_tests::render(cx, handle);
        };
        assert!(!flows(cx), "no motion");

        cx.update(|cx| cx.set_global(Play));
        super::search_tests::render(cx, handle);
        assert!(flows(cx));
        later(cx);
        assert!(flows(cx), "one frame asks for the next");

        press_on(cx, handle, "sidebar.history");
        later(cx);
        assert!(!flows(cx), "another page shows");
        later(cx);
        assert!(!flows(cx));

        press_on(cx, handle, "sidebar.settings");
        rig.models.update(cx, |_, cx| cx.notify());
        cx.update(|cx| cx.set_reduce_motion(true));
        later(cx);
        assert!(!flows(cx), "Reduce Motion");
    }

    /// Where the parts of each row sit: its top, and the left edges of the name and the size,
    /// plus the right edge of the row.
    fn columns(cx: &mut TestAppContext, handle: AnyWindowHandle, rows: usize) -> Vec<[f32; 4]> {
        (0..rows)
            .map(|index| {
                let at = |cx: &mut TestAppContext, part: &str| {
                    bounds(cx, handle, &format!("models.{part}.{index}"))
                };
                let row = at(cx, "row");
                [
                    f32::from(row.top()),
                    f32::from(at(cx, "name").left()),
                    f32::from(at(cx, "size").left()),
                    f32::from(row.right()),
                ]
            })
            .collect()
    }

    #[gpui_kit::test]
    fn no_row_moves_through_delete_download_and_use(cx: &mut TestAppContext) {
        let rig = super::rig(
            cx,
            &[("alpha", ALPHA), ("beta", BETA)],
            Some("alpha"),
            instant(),
        );
        settle(cx, &rig);
        let handle = window(cx, &rig);
        let before = columns(cx, handle, 3);
        let order = |cx: &mut TestAppContext| {
            rig.models.read_with(cx, |models, _| {
                let ids: Vec<_> = models
                    .rows()
                    .iter()
                    .map(|row| row.entry.id.clone())
                    .collect();
                ids
            })
        };
        let ids = order(cx);

        act(cx, &rig, |models, cx| models.delete("beta", cx)).unwrap();
        super::search_tests::render(cx, handle);
        assert_eq!(columns(cx, handle, 3), before, "after delete");
        assert_slot(cx, handle, 1, "download");

        act(cx, &rig, |models, cx| models.download("gamma", cx)).unwrap();
        settle(cx, &rig);
        super::search_tests::render(cx, handle);
        assert_eq!(columns(cx, handle, 3), before, "after download");

        act(cx, &rig, |models, cx| models.select("gamma", cx)).unwrap();
        settle(cx, &rig);
        super::search_tests::render(cx, handle);
        assert_eq!(columns(cx, handle, 3), before, "after a new default");
        assert_eq!(
            order(cx),
            ids,
            "the library keeps its own order and indices"
        );
    }
}

/// At 1x and 2x, from any layout top: the capsule top and the baseline land on whole device
/// pixels, and the space above the caps and below the baseline differs by half a point at most.
#[test]
fn a_badge_centers_its_caps_on_whole_pixels() {
    use super::panel::{BADGE_HEIGHT, badge_place};
    // Bold 10 px caps: SF on the Mac, Inter on Linux (cap height, ascent, descent).
    for (cap, ascent, descent) in [(7.05, 9.52, 2.41), (7.27, 9.69, 2.42)] {
        for scale in [1.0f32, 2.0] {
            for layout_top in [0.0, 10.3, 33.5, 47.75, 120.49] {
                let (top, line_top) = badge_place(layout_top, cap, ascent, descent, scale);
                let baseline = line_top + (BADGE_HEIGHT - ascent - descent) / 2.0 + ascent;
                let whole = |value: f32| ((value * scale) - (value * scale).round()).abs() < 1e-3;
                assert!(
                    whole(top) && whole(baseline),
                    "{scale}x {layout_top}: {top} {baseline}"
                );
                assert!((top - layout_top).abs() <= 0.5 / scale);
                let (above, below) = (baseline - cap - top, top + BADGE_HEIGHT - baseline);
                assert!(
                    (above - below).abs() <= 0.5,
                    "{scale}x {cap}: {above} above, {below} below"
                );
            }
        }
    }
}
