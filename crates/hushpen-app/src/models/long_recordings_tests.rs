use super::super::table::{self, Offer};
use super::super::testkit::{self, Rig, settle};
use super::super::{Transfer, files, model_files};
use super::*;
use crate::storage::Storage;
use gpui_kit::TestAppContext;
use hushpen_core::catalog::{self, SPEECH_DEFAULT};
use hushpen_core::error::DOWNLOAD_FAILED;
use std::sync::Mutex;

const GIB: u64 = 1 << 30;

/// Writes an empty file of the right size for each file of `entry`, with its stamp.
fn place(data: &DataDir, entry: &ModelEntry) {
    for (file, path) in files::paths(data, entry) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::File::create(&path)
            .and_then(|created| created.set_len(file.bytes))
            .unwrap();
        model_files::write_stamp(&path, &file.sha256).unwrap();
    }
}

fn model() -> &'static ModelEntry {
    catalog::embedded().whisper(SPEECH_DEFAULT).unwrap()
}

/// What the fake download does each time it runs. The last one goes on for good.
#[derive(Clone, Copy, PartialEq)]
enum Turn {
    Breaks,
    Works,
}

fn fetch(turns: &[Turn]) -> Arc<Fetch> {
    let turns = Mutex::new(turns.to_vec());
    Arc::new(move |data: &DataDir, progress: &mut dyn FnMut(Progress)| {
        let turn = {
            let mut turns = turns.lock().unwrap();
            if turns.len() > 1 {
                turns.remove(0)
            } else {
                turns[0]
            }
        };
        let total = entry().bytes();
        progress(Progress::Bytes {
            done: total / 4,
            total,
        });
        if turn == Turn::Breaks {
            return Err(Failure {
                code: DOWNLOAD_FAILED,
                detail: "the connection broke".into(),
            });
        }
        place(data, &entry());
        progress(Progress::Verifying);
        Ok(Outcome::Done)
    })
}

fn rig(cx: &mut TestAppContext, turns: &[Turn], prepare: impl FnOnce(&Storage)) -> Rig {
    let transfer: Arc<Transfer> =
        Arc::new(|_, _, _| panic!("the add-on does not come the usual way"));
    testkit::rig_on(
        cx,
        catalog::embedded(),
        transfer,
        Some(fetch(turns)),
        prepare,
    )
}

fn with_model(storage: &Storage) {
    place(&storage.data, model());
}

/// The state of the add-on and the button of its row.
fn now(cx: &mut TestAppContext, rig: &Rig) -> (ModelState, Offer) {
    rig.models.read_with(cx, |models, _| {
        let row = models.row(ID).unwrap();
        (row.state, models.offer(row))
    })
}

fn on_disk(rig: &Rig) -> bool {
    files::folder(&rig.storage.data, &entry()).exists()
}

#[test]
fn only_a_mac_with_apple_silicon_and_enough_memory_gets_it() {
    assert!(fits(Some(14), Some(24 * GIB)));
    assert!(fits(Some(27), Some(128 * GIB)));
    assert!(!fits(Some(13), Some(24 * GIB)), "the engine needs macOS 14");
    assert!(!fits(Some(27), Some(18 * GIB)));
    assert!(!fits(Some(27), None));
    assert!(!fits(None, Some(64 * GIB)), "no Apple silicon");
}

#[gpui_kit::test]
fn a_computer_that_cannot_use_it_has_no_row(cx: &mut TestAppContext) {
    let transfer: Arc<Transfer> = Arc::new(|_, _, _| Ok(Outcome::Cancelled));
    let rig = testkit::rig(cx, catalog::embedded(), transfer, |_| {});
    rig.models.read_with(cx, |models, _| {
        assert!(models.row(ID).is_none());
        let lines = table::lines(models, ModelKind::Speech);
        assert!(!lines.iter().any(|line| line.view.name == entry().name));
    });
}

#[gpui_kit::test]
fn it_stays_under_its_model_for_every_answer_and_follows_the_search(cx: &mut TestAppContext) {
    let rig = rig(cx, &[Turn::Works], with_model);
    let names = |cx: &mut TestAppContext| -> Vec<String> {
        rig.models.read_with(cx, |models, _| {
            table::lines(models, ModelKind::Speech)
                .into_iter()
                .map(|line| line.view.name)
                .collect()
        })
    };
    for talk in [0.0, 0.5, 1.0] {
        rig.models
            .update(cx, |models, cx| models.set_talk(talk, cx));
        let names = names(cx);
        let at = names.iter().position(|name| *name == model().name).unwrap();
        assert_eq!(names[at + 1], entry().name, "at {talk}");
    }
    for (query, shown) in [("long recordings", true), ("whisper small", false)] {
        rig.models
            .update(cx, |models, cx| models.set_query(query.into(), cx));
        assert_eq!(names(cx).contains(&entry().name), shown, "{query}");
    }
}

#[gpui_kit::test]
fn it_waits_for_its_model_and_nothing_downloads_by_itself(cx: &mut TestAppContext) {
    let rig = rig(cx, &[Turn::Works], |_| {});
    settle(cx, &rig);
    assert_eq!(
        now(cx, &rig),
        (ModelState::NotDownloaded, Offer::Busy("Get"))
    );
    let refused = rig.models.update(cx, |models, cx| models.download(ID, cx));
    assert!(refused.unwrap_err().contains(&model().name));
    assert!(rig.work.borrow().is_empty() && !on_disk(&rig));
}

#[gpui_kit::test]
fn get_shows_the_progress_and_remove_takes_every_file(cx: &mut TestAppContext) {
    let rig = rig(cx, &[Turn::Works], with_model);
    assert_eq!(now(cx, &rig), (ModelState::NotDownloaded, Offer::Get));
    rig.models
        .update(cx, |models, cx| models.download(ID, cx))
        .unwrap();
    let total = entry().bytes();
    assert_eq!(
        now(cx, &rig).0,
        ModelState::Downloading { done: 0, total },
        "the whole size from the start"
    );
    settle(cx, &rig);
    assert_eq!(now(cx, &rig), (ModelState::Ready, Offer::Downloaded));
    let engine_finds = |rig: &Rig| {
        let (_, model) = files::paths(&rig.storage.data, model()).next().unwrap();
        encoder::installed(&model).is_some()
    };
    assert!(
        engine_finds(&rig),
        "the next job uses it, without a restart"
    );

    rig.models
        .update(cx, |models, cx| models.delete(ID, cx))
        .unwrap();
    assert_eq!(now(cx, &rig), (ModelState::NotDownloaded, Offer::Get));
    assert!(!on_disk(&rig) && !engine_finds(&rig));
    let default = rig.models.read_with(cx, |models, _| {
        models.row(SPEECH_DEFAULT).map(|row| row.state)
    });
    assert_eq!(default, Some(ModelState::Ready), "its model stays");
}

#[gpui_kit::test]
fn a_broken_connection_offers_retry(cx: &mut TestAppContext) {
    let rig = rig(cx, &[Turn::Breaks, Turn::Works], with_model);
    let get = |cx: &mut TestAppContext| {
        rig.models
            .update(cx, |models, cx| models.download(ID, cx))
            .unwrap();
        settle(cx, &rig);
    };
    get(cx);
    assert_eq!(now(cx, &rig), (ModelState::NotDownloaded, Offer::Retry));
    get(cx);
    assert_eq!(now(cx, &rig), (ModelState::Ready, Offer::Downloaded));
}

#[gpui_kit::test]
fn a_cancel_before_the_worker_starts_gets_nothing(cx: &mut TestAppContext) {
    let rig = rig(cx, &[Turn::Works], with_model);
    rig.models.update(cx, |models, cx| {
        models.download(ID, cx).unwrap();
        models.cancel(ID, cx).unwrap();
    });
    settle(cx, &rig);
    assert_eq!(now(cx, &rig), (ModelState::NotDownloaded, Offer::Get));
    assert!(!on_disk(&rig));
}

/// The real download: a stop part of the way, then Get again, which goes on from the saved part.
#[gpui_kit::test]
#[ignore = "downloads 446 MB"]
fn the_real_download_goes_on_from_where_it_stopped(cx: &mut TestAppContext) {
    fn saved(data: &DataDir) -> u64 {
        std::fs::read_dir(data.downloads_dir())
            .unwrap()
            .map(|file| file.unwrap().metadata().unwrap().len())
            .max()
            .unwrap_or_default()
    }
    let quarter = entry().bytes() / 4;
    let starts = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&starts);
    let fetch: Arc<Fetch> = Arc::new(move |data, progress| {
        let first = seen.lock().unwrap().is_empty();
        let mut from = None;
        let result = encoder::start(data, &mut |step| {
            if let Progress::Bytes { done, .. } = step {
                // The small files come first. The last one is almost the whole download. Its
                // saved part is read again before new bytes come, so its size is what counts.
                if done > 2_000_000 {
                    from.get_or_insert_with(|| saved(data));
                }
                if first && done > quarter {
                    encoder::cancel(data);
                }
            }
            progress(step);
        });
        seen.lock().unwrap().push(from.unwrap_or_default());
        result
    });
    let transfer: Arc<Transfer> = Arc::new(|_, _, _| Ok(Outcome::Cancelled));
    let rig = testkit::rig_on(cx, catalog::embedded(), transfer, Some(fetch), with_model);
    for after in [ModelState::NotDownloaded, ModelState::Ready] {
        rig.models
            .update(cx, |models, cx| models.download(ID, cx))
            .unwrap();
        settle(cx, &rig);
        assert_eq!(now(cx, &rig).0, after);
    }
    let starts = starts.lock().unwrap().clone();
    assert!(starts[0] < quarter / 2, "{starts:?}");
    assert!(starts[1] > quarter / 2, "it started over: {starts:?}");
    rig.models
        .update(cx, |models, cx| models.delete(ID, cx))
        .unwrap();
    assert!(!on_disk(&rig) && rig.downloads().is_empty());
}

#[gpui_kit::test]
fn it_goes_with_its_model(cx: &mut TestAppContext) {
    let rig = rig(cx, &[Turn::Works], |storage| {
        with_model(storage);
        place(&storage.data, &entry());
    });
    settle(cx, &rig);
    assert_eq!(now(cx, &rig).0, ModelState::Ready);
    rig.models
        .update(cx, |models, cx| models.delete(SPEECH_DEFAULT, cx))
        .unwrap();
    assert_eq!(
        now(cx, &rig),
        (ModelState::NotDownloaded, Offer::Busy("Get"))
    );
    assert!(!on_disk(&rig));
}
