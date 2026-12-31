use hushpen_store::db::Database;
use hushpen_store::meeting::{self, SOUND_DAYS, State, Turn};
use hushpen_store::retention::DAY_MS;
use std::fs;
use std::path::Path;

fn open(path: &Path) -> Database {
    Database::open(&path.join("history").join("history.db")).unwrap()
}

fn turn(start_ms: i64, speaker: i64, text: &str) -> Turn {
    Turn {
        start_ms,
        end_ms: start_ms + 900,
        speaker,
        text: text.into(),
    }
}

/// A written down meeting with its two files.
fn made(db: &Database, root: &Path, at: i64) -> meeting::Meeting {
    let mut meeting = meeting::begin(Some("zoom"), "Zoom meeting", true, at);
    for path in [&meeting.mic_path, &meeting.system_path]
        .into_iter()
        .flatten()
    {
        fs::create_dir_all(root.join("meetings")).unwrap();
        fs::write(root.join(path), b"sound").unwrap();
    }
    meeting.state = State::Waiting;
    meeting.duration_ms = 60_000;
    meeting::save(db, &meeting).unwrap();
    let turns = [
        turn(0, 0, "Hello."),
        turn(1_000, 1, "Hi."),
        turn(2_000, 2, "Hey."),
    ];
    let labels = [(0, "You"), (1, "Speaker 1"), (2, "Speaker 2")];
    let labels = labels.map(|(n, label)| (n, label.to_owned()));
    meeting::write_down(db, &meeting.id, &turns, &labels).unwrap();
    meeting::get(db, &meeting.id).unwrap().unwrap()
}

fn shown(db: &Database, id: &str) -> Vec<String> {
    let speakers = meeting::speakers(db, id).unwrap();
    speakers.iter().map(|s| s.shown().to_owned()).collect()
}

#[test]
fn a_meeting_is_written_down_and_its_speakers_get_names() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let found = made(&db, tmp.path(), 5);
    assert_eq!(found.state, State::Ready);
    assert_eq!(meeting::turns(&db, &found.id).unwrap().len(), 3);
    assert_eq!(shown(&db, &found.id), ["You", "Speaker 1", "Speaker 2"]);

    meeting::name_speaker(&db, &found.id, 1, "  Ana  Ruiz ").unwrap();
    assert_eq!(shown(&db, &found.id), ["You", "Ana Ruiz", "Speaker 2"]);
    meeting::name_speaker(&db, &found.id, 1, " ").unwrap();
    assert_eq!(shown(&db, &found.id), ["You", "Speaker 1", "Speaker 2"]);
    assert!(meeting::name_speaker(&db, &found.id, 9, "Bo").is_err());
}

#[test]
fn a_second_pass_keeps_the_names() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let found = made(&db, tmp.path(), 5);
    meeting::name_speaker(&db, &found.id, 1, "Ana").unwrap();
    let labels = [(0, "You".to_owned()), (1, "Speaker 1".to_owned())];
    let turns = [turn(0, 0, "Hello."), turn(1_000, 1, "Hi there.")];
    meeting::write_down(&db, &found.id, &turns, &labels).unwrap();
    assert_eq!(shown(&db, &found.id), ["You", "Ana"]);
    assert_eq!(meeting::turns(&db, &found.id).unwrap()[1].text, "Hi there.");
}

#[test]
fn one_name_for_two_speakers_makes_them_one() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let found = made(&db, tmp.path(), 5);
    meeting::name_speaker(&db, &found.id, 1, "Ana").unwrap();
    meeting::name_speaker(&db, &found.id, 2, "ana").unwrap();
    assert_eq!(shown(&db, &found.id), ["You", "Ana"]);
    let who: Vec<_> = meeting::turns(&db, &found.id).unwrap();
    assert_eq!(who.iter().map(|t| t.speaker).collect::<Vec<_>>(), [0, 1, 1]);
}

#[test]
fn a_delete_takes_the_sound_and_never_leaves_the_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let found = made(&db, tmp.path(), 5);
    let sound = tmp.path().join(found.mic_path.as_ref().unwrap());
    assert!(sound.is_file());
    assert!(meeting::delete(&db, tmp.path(), &found.id).unwrap());
    assert!(!sound.exists());
    assert!(meeting::list(&db).unwrap().is_empty());
    assert!(meeting::turns(&db, &found.id).unwrap().is_empty());
    assert!(!meeting::delete(&db, tmp.path(), &found.id).unwrap());

    let outside = tmp.path().join("outside.wav");
    fs::write(&outside, b"mine").unwrap();
    let mut bad = meeting::begin(None, "Bad", false, 1);
    bad.mic_path = Some("meetings/../outside.wav".into());
    meeting::save(&db, &bad).unwrap();
    assert!(meeting::delete(&db, tmp.path(), &bad.id).is_err());
    assert!(outside.is_file());
}

#[test]
fn old_sound_goes_and_the_words_stay() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let old = made(&db, tmp.path(), 1_000);
    let now = SOUND_DAYS * DAY_MS + 62_000;
    let fresh = made(&db, tmp.path(), now - DAY_MS);
    let mut waiting = meeting::begin(None, "Not written down", false, 1);
    waiting.state = State::Waiting;
    meeting::save(&db, &waiting).unwrap();
    assert_eq!(meeting::sweep(&db, tmp.path(), now, u64::MAX).unwrap(), 1);
    assert!(!tmp.path().join(old.mic_path.unwrap()).exists());
    assert_eq!(meeting::get(&db, &old.id).unwrap().unwrap().mic_path, None);
    assert_eq!(meeting::turns(&db, &old.id).unwrap().len(), 3);
    assert!(tmp.path().join(fresh.mic_path.unwrap()).exists());
    let kept = meeting::get(&db, &waiting.id).unwrap().unwrap();
    assert!(
        kept.mic_path.is_some(),
        "sound without words is never removed"
    );
    assert_eq!(meeting::sweep(&db, tmp.path(), now, u64::MAX).unwrap(), 0);
}

/// Each meeting has two files of 5 bytes.
#[test]
fn the_oldest_sound_goes_when_all_of_it_is_too_much() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let made = [1_000, 2_000, 3_000].map(|at| made(&db, tmp.path(), at));
    let sounds = || {
        let kept = |m: &meeting::Meeting| meeting::get(&db, &m.id).unwrap().unwrap().mic_path;
        made.each_ref().map(|m| kept(m).is_some())
    };
    assert_eq!(meeting::sweep(&db, tmp.path(), 4_000, 30).unwrap(), 0);
    assert_eq!(meeting::sweep(&db, tmp.path(), 4_000, 25).unwrap(), 1);
    assert_eq!(sounds(), [false, true, true]);
    assert_eq!(
        fs::read_dir(tmp.path().join("meetings")).unwrap().count(),
        4
    );
    assert_eq!(meeting::turns(&db, &made[0].id).unwrap().len(), 3);
}

#[test]
fn a_recording_cut_off_by_a_crash_waits_to_be_written_down() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let cut = meeting::begin(Some("teams"), "Teams meeting", true, 1);
    meeting::save(&db, &cut).unwrap();
    assert_eq!(meeting::recover(&db).unwrap(), 1);
    let found = meeting::get(&db, &cut.id).unwrap().unwrap();
    assert_eq!(found.state, State::Waiting);
    assert_eq!(meeting::recover(&db).unwrap(), 0);
}

#[test]
fn the_search_finds_titles_words_and_names() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let first = made(&db, tmp.path(), 5);
    let second = made(&db, tmp.path(), 6);
    meeting::rename(&db, &second.id, "Budget 100%").unwrap();
    meeting::name_speaker(&db, &first.id, 1, "Ana").unwrap();
    let found = |query: &str| {
        let found = meeting::search(&db, query).unwrap();
        found.into_iter().map(|m| m.id).collect::<Vec<_>>()
    };
    assert_eq!(found(" "), [second.id.as_str(), first.id.as_str()]);
    assert_eq!(found("hey"), [second.id.as_str(), first.id.as_str()]);
    assert_eq!(found("0%"), [second.id.as_str()]);
    assert_eq!(found("ana"), [first.id.as_str()]);
    assert_eq!(found("Án"), [first.id.as_str()]);
    assert!(found("nobody").is_empty());
}

#[test]
fn sound_that_cannot_be_removed_does_not_keep_the_older_sound() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let older = made(&db, tmp.path(), 1_000);
    let mut stuck = made(&db, tmp.path(), 2_000);
    // A path that leaves the data folder is refused on every system, like a file held open.
    stuck.mic_path = Some("meetings/../outside.wav".into());
    meeting::save(&db, &stuck).unwrap();
    let now = SOUND_DAYS * DAY_MS + 100_000;
    assert_eq!(meeting::sweep(&db, tmp.path(), now, u64::MAX).unwrap(), 1);
    assert_eq!(
        meeting::get(&db, &older.id).unwrap().unwrap().mic_path,
        None
    );
    assert!(
        meeting::get(&db, &stuck.id)
            .unwrap()
            .unwrap()
            .mic_path
            .is_some()
    );
}
