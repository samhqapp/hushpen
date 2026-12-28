//! A model whose files on disk are an earlier pin of the current files updates by itself.

use super::testkit::{self, Rig, settle};
use super::*;
use gpui_kit::TestAppContext;
use sha2::{Digest, Sha256};
use std::sync::Mutex;

const OLD: &[u8] = b"voice weights v1";
const NEW: &[u8] = b"voice weights, the fixed v2";
const TABLE: &[u8] = b"voice table";

fn sha(body: &[u8]) -> String {
    model_files::hex(&Sha256::digest(body))
}

/// A voice model of two files; the first replaces [`OLD`].
fn catalog() -> &'static Catalog {
    let file = |name: &str, body: &[u8], replaces: Value| {
        json!({"file": name, "bytes": body.len(), "sha256": sha(body), "replaces": replaces,
            "url": format!("https://huggingface.co/test/repo/resolve/main/{name}")})
    };
    testkit::leak(json!({
        "whisper": [],
        "voice": [{"id": "voice", "kind": "voice", "name": "Voice", "license": "MIT",
            "languages": "english",
            "files": [
                file("a.onnx", NEW, json!([{"bytes": OLD.len(), "sha256": sha(OLD)}])),
                file("b.bin", TABLE, json!([])),
            ]}],
    }))
}

fn write(storage: &Storage, name: &str, body: &[u8], stamp: Option<&str>) {
    let dir = storage.data.tts_models_dir().join("voice");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(name), body).unwrap();
    if let Some(hash) = stamp {
        model_files::write_stamp(&dir.join(name), hash).unwrap();
    }
}

/// A transfer that records the files it fetched and writes them as the downloader does.
fn fetching(log: &Arc<Mutex<Vec<String>>>) -> Arc<Transfer> {
    let log = Arc::clone(log);
    Arc::new(
        move |spec: &Spec, _: &AtomicBool, progress: &mut dyn FnMut(Progress)| {
            let name = spec
                .dest
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            progress(Progress::Bytes {
                done: 5,
                total: spec.bytes,
            });
            log.lock().unwrap().push(name.clone());
            std::fs::write(&spec.dest, if name == "a.onnx" { NEW } else { TABLE }).unwrap();
            model_files::write_stamp(&spec.dest, &spec.sha256).unwrap();
            Ok(Outcome::Done)
        },
    )
}

fn rig(cx: &mut TestAppContext, transfer: Arc<Transfer>, a: &[u8], a_stamp: Option<&str>) -> Rig {
    testkit::rig(cx, catalog(), transfer, |storage| {
        write(storage, "a.onnx", a, a_stamp);
        write(storage, "b.bin", TABLE, Some(&sha(TABLE)));
    })
}

fn row(cx: &mut TestAppContext, rig: &Rig) -> (ModelState, bool) {
    rig.models.read_with(cx, |models, _| {
        let row = &models.all_rows()[0];
        (row.state, row.updating)
    })
}

fn notice(cx: &mut TestAppContext, rig: &Rig) -> Option<&'static str> {
    rig.models
        .read_with(cx, |models, _| models.notice().map(|notice| notice.code))
}

#[gpui_kit::test]
fn an_old_pin_updates_in_the_background_and_only_the_changed_file_is_fetched(
    cx: &mut TestAppContext,
) {
    let log = Arc::default();
    let rig = rig(cx, fetching(&log), OLD, Some(&sha(OLD)));
    let (state, updating) = row(cx, &rig);
    assert!(matches!(state, ModelState::Downloading { .. }), "{state:?}");
    assert!(updating);
    assert_eq!(notice(cx, &rig), None, "an update is not an error");

    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::Ready, false));
    assert_eq!(notice(cx, &rig), None);
    assert_eq!(*log.lock().unwrap(), ["a.onnx"]);
    let folder = rig.storage.data.tts_models_dir().join("voice");
    assert_eq!(std::fs::read(folder.join("a.onnx")).unwrap(), NEW);
}

#[gpui_kit::test]
fn an_old_file_without_a_stamp_updates_too(cx: &mut TestAppContext) {
    let log = Arc::default();
    let rig = rig(cx, fetching(&log), OLD, None);
    assert!(row(cx, &rig).1);
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::Ready, false));
}

#[gpui_kit::test]
fn the_state_json_tells_that_a_row_is_updating(cx: &mut TestAppContext) {
    let rig = rig(cx, fetching(&Arc::default()), OLD, Some(&sha(OLD)));
    let state = rig.models.read_with(cx, |models, _| models.state_json());
    assert_eq!(state["voice_models"][0]["state"], "downloading");
    assert_eq!(state["voice_models"][0]["updating"], true);
}

#[gpui_kit::test]
fn a_file_that_matches_no_pin_still_fails_verification(cx: &mut TestAppContext) {
    let log = Arc::default();
    let rig = rig(cx, fetching(&log), b"some other file", None);
    assert_eq!(row(cx, &rig), (ModelState::Failed, false));
    assert_eq!(notice(cx, &rig), Some(MODEL_HASH_MISMATCH));
    assert!(log.lock().unwrap().is_empty());
}

#[gpui_kit::test]
fn a_stamp_with_another_hash_is_not_the_old_pin(cx: &mut TestAppContext) {
    let rig = rig(cx, fetching(&Arc::default()), OLD, Some(&sha(b"other")));
    assert_eq!(row(cx, &rig), (ModelState::Failed, false));
}

#[gpui_kit::test]
fn an_old_file_beside_a_damaged_one_is_not_an_update(cx: &mut TestAppContext) {
    let rig = testkit::rig(cx, catalog(), fetching(&Arc::default()), |storage| {
        write(storage, "a.onnx", OLD, Some(&sha(OLD)));
        write(storage, "b.bin", b"cut", None);
    });
    assert_eq!(row(cx, &rig), (ModelState::Failed, false));
}

#[gpui_kit::test]
fn an_update_the_network_stops_is_quiet_and_can_be_downloaded_again(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        Arc::new(|_: &Spec, _: &AtomicBool, _: &mut dyn FnMut(Progress)| {
            Err(Failure {
                code: DOWNLOAD_FAILED,
                detail: "offline".into(),
            })
        }),
        OLD,
        Some(&sha(OLD)),
    );
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::NotDownloaded, false));
    assert_eq!(notice(cx, &rig), None);
    rig.models
        .update(cx, |models, cx| models.download("voice", cx))
        .unwrap();
    assert!(
        !row(cx, &rig).1,
        "a download the user starts is not an update"
    );
}

#[gpui_kit::test]
fn an_update_whose_download_does_not_match_its_hash_says_so(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        Arc::new(|_: &Spec, _: &AtomicBool, _: &mut dyn FnMut(Progress)| {
            Err(Failure {
                code: MODEL_HASH_MISMATCH,
                detail: "wrong".into(),
            })
        }),
        OLD,
        Some(&sha(OLD)),
    );
    settle(cx, &rig);
    assert_eq!(notice(cx, &rig), Some(MODEL_HASH_MISMATCH));
    let dir = rig.storage.data.tts_models_dir().join("voice");
    assert_eq!(std::fs::read(dir.join("a.onnx")).unwrap(), OLD);
    let entry = &catalog().voice[0];
    assert!(files::fallback_ready(&dir, entry));
    assert!(rig.models.update(cx, |models, _| models.scan()).is_empty());
    open_models(cx, &rig);
    assert!(rig.work.borrow().is_empty(), "a rejected pin must not loop");
    let mut newer = entry.clone();
    newer.files[0].sha256 = sha(b"next pin");
    assert!(!files::fallback_ready(&dir, &newer));
    std::fs::remove_file(model_files::stamp_path(&dir.join("b.bin"))).unwrap();
    assert!(!files::fallback_ready(&dir, entry));
}

#[test]
fn a_failed_trial_load_keeps_the_previous_weights_and_runtime() {
    use hushpen_core::kokoro;
    let tmp = tempfile::tempdir().unwrap();
    let data = hushpen_store::data_dir::DataDir::open(tmp.path()).unwrap();
    let mut entry = catalog().voice[0].clone();
    entry.id = kokoro::MODEL_ID.to_owned();
    let dir = files::folder(&data, &entry);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("a.onnx");
    std::fs::write(&old, OLD).unwrap();
    std::fs::write(dir.join("b.bin"), TABLE).unwrap();
    model_files::write_stamp(&dir.join("b.bin"), &sha(TABLE)).unwrap();
    let runtime = dir.join(kokoro::RUN_MODEL_FILE);
    std::fs::write(&runtime, b"working runtime").unwrap();
    let download =
        files::Download::new(dir.clone(), files::missing_specs(&data, &entry), true).unwrap();
    let fetch = fetching(&Arc::default());
    let result = download.run(&entry, &*fetch, &mut |_| {}, |candidate| {
        assert_eq!(std::fs::read(candidate.join("a.onnx")).unwrap(), NEW);
        assert_eq!(std::fs::read(candidate.join("b.bin")).unwrap(), TABLE);
        std::fs::write(candidate.join(kokoro::RUN_MODEL_FILE), b"bad runtime").unwrap();
        Err("native load failed".into())
    });
    assert_eq!(result.unwrap_err().code, MODEL_OPEN_FAILED);
    drop(download);
    assert_eq!(std::fs::read(&old).unwrap(), OLD);
    assert_eq!(std::fs::read(runtime).unwrap(), b"working runtime");
    files::reject(&dir, &entry);
    assert!(
        files::fallback_ready(&dir, &entry),
        "the old file was rehashed"
    );
    std::fs::write(&old, b"wrong").unwrap();
    assert!(!files::fallback_ready(&dir, &entry));
}

/// The Kokoro weights of the other processor: a Mac that had the uint8 ones for a while goes back
/// to the smaller q8f16 ones (#190), and the other way around on ARM Linux. Empty files of the
/// pinned sizes stand in for the real ones: nothing here reads their content.
#[test]
fn the_other_kokoro_weights_update_leave_the_disk_and_can_serve_as_fallback() {
    use hushpen_core::kokoro;
    const Q8F16: (u64, &str) = (
        86_033_585,
        "04c658aec1b6008857c2ad10f8c589d4180d0ec427e7e6118ceb487e215c3cd0",
    );
    const UINT8: (u64, &str) = (
        177_464_632,
        "6607a397d77b8514065420b7c1e7320117f7aabfdb45ce15f0050c5b0fe75aea",
    );
    let (old_bytes, old_sha) = if cfg!(target_vendor = "apple") {
        UINT8
    } else {
        Q8F16
    };
    let tmp = tempfile::tempdir().unwrap();
    let data = hushpen_store::data_dir::DataDir::open(tmp.path()).unwrap();
    let entry = hushpen_core::catalog::embedded()
        .voice(kokoro::MODEL_ID)
        .unwrap();
    let dir = files::folder(&data, entry);
    std::fs::create_dir_all(&dir).unwrap();
    let place_at = |path: &std::path::Path, bytes: u64, hash: &str| {
        std::fs::File::create(path).unwrap().set_len(bytes).unwrap();
        model_files::write_stamp(path, hash).unwrap();
    };
    let place = |name: &str, bytes: u64, hash: &str| place_at(&dir.join(name), bytes, hash);
    let weights = &entry.files[0];
    assert_eq!(weights.file, kokoro::MODEL_FILE);
    assert_ne!(weights.bytes, old_bytes);
    place(kokoro::MODEL_FILE, old_bytes, old_sha);
    // The worker's loadable copy is as large as the weights it comes from.
    place(kokoro::RUN_MODEL_FILE, old_bytes, old_sha);
    for file in &entry.files[1..] {
        place(&file.file, file.bytes, &file.sha256);
    }

    assert!(files::is_update(&dir, entry), "not damaged: an update");
    let specs = files::missing_specs(&data, entry);
    assert_eq!(specs.len(), 1, "the voices and tokens stay");
    assert_eq!(specs[0].dest, dir.join(kokoro::MODEL_FILE));
    assert_eq!(
        (specs[0].bytes, specs[0].sha256.as_str()),
        (weights.bytes, weights.sha256.as_str())
    );
    assert!(
        files::required_space(entry, &specs) > 2 * weights.bytes,
        "room for the download and the runtime copy, with the old file still there"
    );

    // The old weights read aloud again only after the new ones were refused.
    assert!(!files::fallback_ready(&dir, entry));
    files::reject(&dir, entry);
    assert!(files::fallback_ready(&dir, entry));

    // A file of the old size that its stamp gives another hash is damaged.
    let old = dir.join(kokoro::MODEL_FILE);
    model_files::write_stamp(&old, &"0".repeat(64)).unwrap();
    assert!(!files::is_update(&dir, entry));
    assert!(!files::fallback_ready(&dir, entry));
    model_files::write_stamp(&old, old_sha).unwrap();

    // The new weights take the place of the old ones and of their loadable copy.
    let download = files::Download::new(dir.clone(), specs, true).unwrap();
    let transfer = move |spec: &Spec, _: &AtomicBool, _: &mut dyn FnMut(Progress)| {
        place_at(&spec.dest, spec.bytes, &spec.sha256);
        Ok(Outcome::Done)
    };
    let outcome = download.run(entry, &transfer, &mut |_| {}, |candidate| {
        let runtime = candidate.join(kokoro::RUN_MODEL_FILE);
        place_at(&runtime, weights.bytes, &weights.sha256);
        Ok(())
    });
    assert_eq!(outcome.unwrap(), Outcome::Done);
    download.install().unwrap();
    drop(download);
    assert!(!files::is_update(&dir, entry));
    assert!(files::missing_specs(&data, entry).is_empty());
    let sizes: Vec<u64> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|file| file.unwrap().metadata().unwrap().len())
        .collect();
    assert!(!sizes.contains(&old_bytes), "{sizes:?}");
    assert_eq!(
        sizes.iter().filter(|size| **size == weights.bytes).count(),
        2
    );
}

#[test]
fn a_resumed_kokoro_update_still_needs_the_entire_runtime_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let data = hushpen_store::data_dir::DataDir::open(tmp.path()).unwrap();
    let entry = hushpen_core::catalog::embedded()
        .voice(hushpen_core::kokoro::MODEL_ID)
        .unwrap();
    let specs = files::missing_specs(&data, entry);
    std::fs::create_dir_all(data.downloads_dir()).unwrap();
    let weights = &specs[0];
    std::fs::File::create(&weights.partial)
        .unwrap()
        .set_len(weights.bytes - 1)
        .unwrap();
    let specs = &specs[..1];
    assert_eq!(files::bytes_to_fetch(specs), 1);
    let needed = files::required_space(entry, specs);
    assert!(!model_files::has_room(weights.bytes, needed));
    assert!(model_files::has_room(weights.bytes * 2, needed));
    std::fs::File::create(&weights.partial)
        .unwrap()
        .set_len(weights.bytes + 1)
        .unwrap();
    assert_eq!(files::bytes_to_fetch(specs), weights.bytes);
}

#[gpui_kit::test]
fn a_late_stamp_error_rolls_back_weights_and_allows_a_manual_retry(cx: &mut TestAppContext) {
    let rig = testkit::rig(cx, catalog(), fetching(&Arc::default()), |storage| {
        write(storage, "a.onnx", OLD, Some(&sha(OLD)));
        let table = storage.data.tts_models_dir().join("voice/b.bin");
        std::fs::create_dir(model_files::stamp_path(&table)).unwrap();
    });
    settle(cx, &rig);
    assert_eq!(notice(cx, &rig), Some(MODEL_OPEN_FAILED));
    let dir = rig.storage.data.tts_models_dir().join("voice");
    let old = dir.join("a.onnx");
    assert_eq!(std::fs::read(&old).unwrap(), OLD);
    assert_eq!(
        model_files::check(&old, OLD.len() as u64, &sha(OLD)),
        model_files::Check::Ready
    );
    open_models(cx, &rig);
    assert!(rig.work.borrow().is_empty());
    std::fs::remove_dir(model_files::stamp_path(&dir.join("b.bin"))).unwrap();
    rig.models
        .update(cx, |models, cx| models.retry_download(cx));
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::Ready, false));
    assert_eq!(std::fs::read(old).unwrap(), NEW);
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 4);
}

#[gpui_kit::test]
fn cancelling_after_the_worker_finishes_keeps_every_installed_file(cx: &mut TestAppContext) {
    let rig = rig(cx, fetching(&Arc::default()), OLD, Some(&sha(OLD)));
    let dir = rig.storage.data.tts_models_dir().join("voice");
    let job = rig.work.borrow_mut().pop_front().unwrap();
    job(); // The worker has sent Done, but the main thread has not accepted it.
    rig.models
        .update(cx, |models, cx| models.cancel("voice", cx))
        .unwrap();
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::NotDownloaded, false));
    for (name, body) in [("a.onnx", OLD), ("b.bin", TABLE)] {
        let path = dir.join(name);
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert_eq!(
            model_files::check(&path, body.len() as u64, &sha(body)),
            model_files::Check::Ready
        );
    }
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 4);
}

#[gpui_kit::test]
fn cancelling_an_update_leaves_a_plain_not_downloaded_row(cx: &mut TestAppContext) {
    let rig = rig(cx, fetching(&Arc::default()), OLD, Some(&sha(OLD)));
    rig.models
        .update(cx, |models, cx| models.cancel("voice", cx))
        .unwrap();
    assert_eq!(row(cx, &rig), (ModelState::NotDownloaded, false));
}

/// Fails with a network error while `offline` is set, and fetches like [`fetching`] after.
fn flaky(offline: &Arc<AtomicBool>, log: &Arc<Mutex<Vec<String>>>) -> Arc<Transfer> {
    let (offline, online) = (Arc::clone(offline), fetching(log));
    Arc::new(
        move |spec: &Spec, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)| {
            if offline.load(Ordering::Relaxed) {
                return Err(Failure {
                    code: DOWNLOAD_FAILED,
                    detail: "offline".into(),
                });
            }
            online(spec, cancel, progress)
        },
    )
}

fn open_models(cx: &mut TestAppContext, rig: &Rig) {
    rig.models.update(cx, |models, cx| models.opened(cx));
}

#[gpui_kit::test]
fn opening_models_retries_an_update_the_network_stopped(cx: &mut TestAppContext) {
    let (offline, log) = (Arc::new(AtomicBool::new(true)), Arc::default());
    let rig = rig(cx, flaky(&offline, &log), OLD, Some(&sha(OLD)));
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::NotDownloaded, false));

    offline.store(false, Ordering::Relaxed);
    open_models(cx, &rig);
    let (state, updating) = row(cx, &rig);
    assert!(matches!(state, ModelState::Downloading { .. }), "{state:?}");
    assert!(updating, "the retry shows Updating, not a plain download");
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::Ready, false));
    assert_eq!(notice(cx, &rig), None);
    assert_eq!(*log.lock().unwrap(), ["a.onnx"]);
}

#[gpui_kit::test]
fn opening_models_again_while_the_retry_runs_starts_nothing_more(cx: &mut TestAppContext) {
    let (offline, log) = (Arc::new(AtomicBool::new(true)), Arc::default());
    let rig = rig(cx, flaky(&offline, &log), OLD, Some(&sha(OLD)));
    settle(cx, &rig);
    offline.store(false, Ordering::Relaxed);
    open_models(cx, &rig);
    open_models(cx, &rig);
    settle(cx, &rig);
    assert_eq!(*log.lock().unwrap(), ["a.onnx"]);
}

#[gpui_kit::test]
fn opening_models_while_still_offline_stays_quiet_and_tries_next_time(cx: &mut TestAppContext) {
    let (offline, log) = (Arc::new(AtomicBool::new(true)), Arc::default());
    let rig = rig(cx, flaky(&offline, &log), OLD, Some(&sha(OLD)));
    settle(cx, &rig);
    open_models(cx, &rig);
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::NotDownloaded, false));
    assert_eq!(notice(cx, &rig), None);

    offline.store(false, Ordering::Relaxed);
    open_models(cx, &rig);
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::Ready, false));
}

#[gpui_kit::test]
fn opening_models_does_not_retry_an_update_the_user_cancelled(cx: &mut TestAppContext) {
    let rig = rig(cx, fetching(&Arc::default()), OLD, Some(&sha(OLD)));
    rig.models
        .update(cx, |models, cx| models.cancel("voice", cx))
        .unwrap();
    settle(cx, &rig);
    open_models(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::NotDownloaded, false));
}

#[gpui_kit::test]
fn opening_models_does_not_touch_a_model_that_never_had_an_update(cx: &mut TestAppContext) {
    let rig = testkit::rig(cx, catalog(), fetching(&Arc::default()), |_| {});
    open_models(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::NotDownloaded, false));
}

/// Kokoro, which has no model until the switch goes on.
struct Kokoro(AtomicBool);

impl hushpen_speech::SpeechEngine for Kokoro {
    fn voices(&self) -> Result<Vec<hushpen_speech::Voice>, hushpen_speech::SpeechError> {
        if self.0.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        Err(hushpen_speech::SpeechError::new(
            hushpen_core::error::SPEECH_UNAVAILABLE,
            "no model",
        ))
    }

    fn speak(
        &self,
        _: &str,
        _: Option<&str>,
        _: f32,
    ) -> Result<hushpen_speech::Pcm, hushpen_speech::SpeechError> {
        unreachable!("nothing is read")
    }
}

#[gpui_kit::test]
fn read_aloud_stops_saying_updating_as_soon_as_the_job_is_cancelled(cx: &mut TestAppContext) {
    use crate::read_aloud::{Parts, ReadAloud};
    use crate::tts_host::VoiceModel;
    use hushpen_core::kokoro;
    cx.update(gpui_kit::init);
    let mut catalog = catalog().clone();
    catalog.voice[0].id = kokoro::MODEL_ID.to_owned();
    let rig = testkit::rig(
        cx,
        Box::leak(Box::new(catalog)),
        fetching(&Arc::default()),
        |storage| {
            let dir = storage.data.tts_models_dir().join(kokoro::MODEL_ID);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("a.onnx"), OLD).unwrap();
        },
    );
    let host = &rig.storage.voice_models;
    let parts = Parts {
        storage: Rc::clone(&rig.storage),
        kokoro: host.engine(VoiceModel::Kokoro),
        phonon: host.engine(VoiceModel::Phonon),
        neutts: host.engine(VoiceModel::NeuTts),
        spawn: Rc::new(|job| {
            job();
            Ok(())
        }),
        silent: true,
    };
    let read = cx
        .add_empty_window()
        .update(|window, cx| gpui_kit::AppContext::new(cx, |cx| ReadAloud::new(parts, window, cx)));
    read.update(cx, |read, cx| read.follow_models(&rig.models, cx));
    cx.run_until_parked();
    assert!(read.read_with(cx, |read, _| read.updating()));
    rig.models
        .update(cx, |models, cx| models.cancel(kokoro::MODEL_ID, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(read.read_with(cx, |read, _| read.needs_model() && !read.updating()));
}

#[gpui_kit::test]
fn read_aloud_can_speak_as_soon_as_its_model_is_downloaded(cx: &mut TestAppContext) {
    use crate::read_aloud::{Parts, ReadAloud};
    cx.update(gpui_kit::init);
    let rig = testkit::rig(cx, catalog(), fetching(&Arc::default()), |storage| {
        std::fs::create_dir_all(storage.data.tts_models_dir().join("voice")).unwrap();
    });
    settle(cx, &rig);
    let kokoro = Arc::new(Kokoro(AtomicBool::new(false)));
    let parts = Parts {
        storage: Rc::clone(&rig.storage),
        kokoro: kokoro.clone(),
        phonon: kokoro.clone(),
        neutts: kokoro.clone(),
        spawn: Rc::new(|job| {
            job();
            Ok(())
        }),
        silent: true,
    };
    let read = cx
        .add_empty_window()
        .update(|window, cx| gpui_kit::AppContext::new(cx, |cx| ReadAloud::new(parts, window, cx)));
    read.update(cx, |read, cx| read.follow_models(&rig.models, cx));
    cx.run_until_parked();
    assert!(read.read_with(cx, |read, _| read.needs_model()));

    kokoro.0.store(true, Ordering::Relaxed);
    rig.models
        .update(cx, |models, cx| models.download("voice", cx))
        .unwrap();
    settle(cx, &rig);
    assert_eq!(row(cx, &rig), (ModelState::Ready, false));
    assert!(!read.read_with(cx, |read, _| read.needs_model()));
}

#[test]
fn the_status_word_is_updating_with_the_percent_and_never_red() {
    let palette = crate::theme::Palette::of(crate::theme::Appearance::Dark);
    let state = ModelState::Downloading {
        done: 42,
        total: 100,
    };
    assert_eq!(
        panel::state_word(palette, state, false, true),
        Some(("Updating 42%".to_owned(), palette.label))
    );
    let starting = ModelState::Downloading { done: 0, total: 0 };
    assert_eq!(
        panel::status_text(palette, starting, false, true),
        "Updating"
    );
    assert_eq!(panel::status_text(palette, state, false, false), "42%");
}
