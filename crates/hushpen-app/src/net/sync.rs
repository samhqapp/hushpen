//! One sync of notes and history with the paired servers, outside the UI thread. A server
//! stores sealed pages and passes them between the devices that have the sync key.

use crate::remote_jobs::Router;
use hushpen_core::sync::GroupKey;
use hushpen_core::sync::relay::{Failure, Relay, round};
use hushpen_remote::Identity;
use hushpen_remote::sync::RelayClient;
use hushpen_store::db::{Database, MIGRATIONS};
use hushpen_store::settings::RemoteDevice;
use hushpen_store::sync::Device;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// What one sync needs. All of it can move to another thread.
pub struct Job {
    pub database: PathBuf,
    /// The data folder, which holds the recordings.
    pub root: PathBuf,
    pub key: GroupKey,
    pub identity: Identity,
    pub servers: Vec<RemoteDevice>,
    pub router: Arc<Router>,
}

/// Why a server took no part in a sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// It is off or not on this network. The next sync tries again.
    Unreachable,
    /// Its Hushpen is from before sync.
    Outdated,
    /// It has no room for more sync data.
    Full,
    Other(String),
}

/// What one sync did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Notes and dictations that arrived here or changed here.
    pub received: u64,
    /// Pages of this computer's changes that a server stored.
    pub sent: u64,
    /// The servers that took part.
    pub reached: usize,
    /// Each server that took no part, by name.
    pub failed: Vec<(String, Problem)>,
    /// Streams of other devices that this computer could not open.
    pub unreadable: u64,
    /// Why this computer's own database stopped the sync.
    pub local: Option<String>,
    /// The recordings of dictations that another device deleted, as the database names them.
    pub removed: Vec<String>,
}

/// Syncs with every server in turn and removes the recordings of deleted dictations.
pub fn run(job: Job) -> Report {
    // A connection of its own: the app's stays on the UI thread. Not `Database::open`, which
    // starts a new database when it finds this one damaged.
    let db = match Database::open_with_migrations(&job.database, MIGRATIONS) {
        Ok(db) => db,
        Err(error) => {
            return Report {
                local: Some(error.to_string()),
                ..Report::default()
            };
        }
    };
    let servers = job.servers.iter().map(|server| {
        let relay = job
            .router
            .connect(&job.identity, server)
            .map_err(|_| Problem::Unreachable)
            .and_then(|stream| RelayClient::open(stream, &job.key).map_err(problem));
        (server.device.name.clone(), relay)
    });
    let report = sync_with(&db, &job.key, servers);
    remove_recordings(&job.root, &report.removed);
    log::info!(
        "SYNC_DONE received={} sent={} reached={} failed={} unreadable={}",
        report.received,
        report.sent,
        report.reached,
        report.failed.len(),
        report.unreadable
    );
    report
}

fn problem(failure: Failure) -> Problem {
    match failure {
        Failure::Outdated => Problem::Outdated,
        Failure::Full => Problem::Full,
        Failure::Relay(text) | Failure::Local(text) => Problem::Other(text),
    }
}

/// One round with each relay. A server that fails is named in the report and the next one
/// still runs; a failure of this database ends the sync.
pub fn sync_with<R: Relay>(
    db: &Database,
    key: &GroupKey,
    servers: impl IntoIterator<Item = (String, Result<R, Problem>)>,
) -> Report {
    let mut report = Report::default();
    for (name, relay) in servers {
        let mut relay = match relay {
            Ok(relay) => relay,
            Err(problem) => {
                report.failed.push((name, problem));
                continue;
            }
        };
        let mut device = Device::new(db, key);
        let outcome = round(&mut device, &mut relay);
        // Pages applied before a failure are saved, and so are their deletions.
        report.removed.append(&mut device.removed_audio);
        match outcome {
            Ok(outcome) => {
                report.received += outcome.received;
                report.sent += outcome.sent;
                report.unreadable += outcome.rejected;
                report.reached += 1;
            }
            Err(Failure::Local(text)) => {
                report.local = Some(text);
                break;
            }
            Err(failure) => report.failed.push((name, problem(failure))),
        }
    }
    report
}

/// Deletes the recordings under `root`. A name that is not a plain path inside the data folder
/// is left alone.
fn remove_recordings(root: &Path, recordings: &[String]) {
    for recording in recordings {
        let path = Path::new(recording);
        let inside = path
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        if !inside || recording.is_empty() {
            continue;
        }
        match std::fs::remove_file(root.join(path)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("SYNC_RECORDING_KEPT {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_core::notes::{Kind, structure};
    use hushpen_core::sync::relay::Memory;
    use hushpen_store::history::{self, Row};
    use hushpen_store::note::{self, Note};

    fn open(folder: &Path, name: &str) -> Database {
        Database::open(&folder.join(name)).unwrap()
    }

    fn note(db: &Database, id: &str, text: &str) {
        let mut note = Note::new(structure(Kind::Note, text), text, "notes", 1);
        note.id = id.into();
        note::save(db, &note, &[]).unwrap();
    }

    fn dictation(db: &Database, id: &str, audio: &str) {
        let row = Row {
            id: id.into(),
            kind: "dictation".into(),
            status: "completed".into(),
            final_text: Some("Call Ana".into()),
            audio_path: Some(audio.into()),
            ..Row::default()
        };
        history::save(db, &row, &[]).unwrap();
    }

    fn one(relay: &mut Memory) -> [(String, Result<&mut Memory, Problem>); 1] {
        [("server".into(), Ok(relay))]
    }

    #[test]
    fn two_computers_meet_through_one_server_and_a_dead_server_does_not_stop_them() {
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = (open(folder.path(), "a"), open(folder.path(), "b"));
        let key = GroupKey::generate().unwrap();
        let mut relay = Memory::default();
        note(&a, "one", "Buy oat milk.");
        let servers = [
            ("off".to_owned(), Err(Problem::Unreachable)),
            ("old".to_owned(), Err(Problem::Outdated)),
            ("on".to_owned(), Ok(&mut relay)),
        ];
        let first = sync_with(&a, &key, servers);
        assert_eq!((first.received, first.sent, first.reached), (0, 1, 1));
        assert_eq!(
            first.failed,
            [
                ("off".to_owned(), Problem::Unreachable),
                ("old".to_owned(), Problem::Outdated)
            ]
        );
        let second = sync_with(&b, &key, one(&mut relay));
        assert_eq!((second.received, second.reached), (1, 1));
        assert!(second.failed.is_empty() && second.local.is_none());
        assert_eq!(note::get(&b, "one").unwrap(), note::get(&a, "one").unwrap());
        assert_eq!(
            sync_with(&b, &key, one(&mut relay)),
            Report {
                reached: 1,
                ..Report::default()
            }
        );
    }

    #[test]
    fn a_full_server_is_named_and_a_broken_database_ends_the_sync() {
        let folder = tempfile::tempdir().unwrap();
        let a = open(folder.path(), "a");
        let key = GroupKey::generate().unwrap();
        note(&a, "one", "Buy oat milk.");
        let mut full = Memory::default();
        full.room = Some(0);
        let mut other = Memory::default();
        let servers = [
            ("small".to_owned(), Ok(&mut full)),
            ("big".to_owned(), Ok(&mut other)),
        ];
        let report = sync_with(&a, &key, servers);
        assert_eq!(report.failed, [("small".to_owned(), Problem::Full)]);
        assert_eq!((report.sent, report.reached), (1, 1));

        // A page from another device that this database cannot save.
        let b = open(folder.path(), "b");
        sync_with(&b, &key, one(&mut other));
        b.connection()
            .execute_batch(
                "CREATE TEMP TRIGGER no_room BEFORE INSERT ON note
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
            )
            .unwrap();
        note(&a, "two", "Second.");
        sync_with(&a, &key, one(&mut other));
        let mut never = Memory::default();
        let servers = [
            ("big".to_owned(), Ok(&mut other)),
            ("never".to_owned(), Ok(&mut never)),
        ];
        let report = sync_with(&b, &key, servers);
        assert!(
            report
                .local
                .as_deref()
                .is_some_and(|text| text.contains("disk full"))
        );
        assert_eq!(report.reached, 0);
        assert!(
            never.sources().is_empty(),
            "the sync stopped at the failure"
        );
    }

    #[test]
    fn a_whole_sync_removes_the_recording_of_a_dictation_deleted_elsewhere() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("data");
        std::fs::create_dir_all(root.join("audio")).unwrap();
        let (a, b) = (open(&root, "history.db"), open(folder.path(), "b"));
        let key = GroupKey::generate().unwrap();
        let mut relay = Memory::default();
        dictation(&a, "spoken", "audio/spoken.wav");
        std::fs::write(root.join("audio/spoken.wav"), b"RIFF").unwrap();
        std::fs::write(root.join("audio/other.wav"), b"RIFF").unwrap();
        sync_with(&a, &key, one(&mut relay));
        sync_with(&b, &key, one(&mut relay));
        history::clear(&b).unwrap();
        sync_with(&b, &key, one(&mut relay));

        let report = sync_with(&a, &key, one(&mut relay));
        assert_eq!(report.removed, ["audio/spoken.wav"]);
        assert!(history::get(&a, "spoken").unwrap().is_none());
        remove_recordings(&root, &report.removed);
        assert!(!root.join("audio/spoken.wav").exists());
        assert!(root.join("audio/other.wav").exists());
    }

    #[test]
    fn a_recording_name_that_leaves_the_data_folder_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("data");
        std::fs::create_dir_all(&root).unwrap();
        let outside = folder.path().join("outside.wav");
        std::fs::write(&outside, b"RIFF").unwrap();
        let names = [
            "../outside.wav".to_owned(),
            outside.to_string_lossy().into_owned(),
            String::new(),
            "audio/missing.wav".to_owned(),
        ];
        remove_recordings(&root, &names);
        assert!(outside.exists());
        assert!(root.exists());
    }

    #[test]
    fn a_job_with_no_server_reads_the_database_and_reports_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("history.db");
        note(&Database::open(&path).unwrap(), "one", "Buy oat milk.");
        let job = |database: PathBuf| Job {
            database,
            root: folder.path().to_owned(),
            key: GroupKey::generate().unwrap(),
            identity: Identity::generate().unwrap(),
            servers: Vec::new(),
            router: Arc::default(),
        };
        assert_eq!(run(job(path)), Report::default());
        // A folder is no database. The sync says so and starts no new one in its place.
        let report = run(job(folder.path().to_owned()));
        assert!(report.local.is_some());
        assert!(folder.path().is_dir());
    }
}
