//! Recorded meetings: the two sound files, who said what, and the names of the speakers.
//!
//! No voice data is stored: a speaker is a number inside one meeting, and a name is only what
//! the user typed.

use crate::db::Database;
use crate::history::{self, ensure_writable, in_savepoint};
use crate::{Error, Result};
use hushpen_core::speakers::clean_name;
use rusqlite::{OptionalExtension as _, Row as SqlRow, params};
use std::fs;
use std::io;
use std::path::{Component, Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Recording,
    /// Recorded, not yet written down.
    Waiting,
    Ready,
    Failed,
}

impl State {
    fn key(self) -> &'static str {
        match self {
            Self::Recording => "recording",
            Self::Waiting => "waiting",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "recording" => Self::Recording,
            "waiting" => Self::Waiting,
            "ready" => Self::Ready,
            _ => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meeting {
    pub id: String,
    /// `hushpen_core::meeting::App::key`, or `None` for a recording started by hand.
    pub app: Option<String>,
    pub title: String,
    pub started_at: i64,
    pub duration_ms: i64,
    pub state: State,
    pub error: Option<String>,
    /// Relative to the data folder. `None` once the sound is removed.
    pub mic_path: Option<String>,
    pub system_path: Option<String>,
}

/// What one person said without a break.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub start_ms: i64,
    pub end_ms: i64,
    pub speaker: i64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speaker {
    pub speaker: i64,
    /// What the app calls them: "You", "Other person", or "Speaker 1".
    pub label: String,
    /// What the user calls them.
    pub name: Option<String>,
}

impl Speaker {
    pub fn shown(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.label)
    }
}

const COLUMNS: &str =
    "id, app, title, started_at, duration_ms, state, error, mic_path, system_path";

fn read(row: &SqlRow<'_>) -> rusqlite::Result<Meeting> {
    Ok(Meeting {
        id: row.get(0)?,
        app: row.get(1)?,
        title: row.get(2)?,
        started_at: row.get(3)?,
        duration_ms: row.get(4)?,
        state: State::from_key(&row.get::<_, String>(5)?),
        error: row.get(6)?,
        mic_path: row.get(7)?,
        system_path: row.get(8)?,
    })
}

/// Saves a meeting, or replaces what is known about it. Its turns and names stay.
pub fn save(db: &Database, meeting: &Meeting) -> Result<()> {
    ensure_writable(db)?;
    db.connection().execute(
        &format!(
            "INSERT INTO meeting ({COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(id) DO UPDATE SET app = ?2, title = ?3, started_at = ?4,
             duration_ms = ?5, state = ?6, error = ?7, mic_path = ?8, system_path = ?9"
        ),
        params![
            meeting.id,
            meeting.app,
            meeting.title,
            meeting.started_at,
            meeting.duration_ms,
            meeting.state.key(),
            meeting.error,
            meeting.mic_path,
            meeting.system_path
        ],
    )?;
    Ok(())
}

pub fn get(db: &Database, id: &str) -> Result<Option<Meeting>> {
    Ok(db
        .connection()
        .query_row(
            &format!("SELECT {COLUMNS} FROM meeting WHERE id = ?1"),
            [id],
            read,
        )
        .optional()?)
}

/// Every meeting, newest first.
pub fn list(db: &Database) -> Result<Vec<Meeting>> {
    let mut statement = db.connection().prepare_cached(&format!(
        "SELECT {COLUMNS} FROM meeting ORDER BY started_at DESC, id DESC"
    ))?;
    let meetings = statement
        .query_map([], read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(meetings)
}

/// The meetings with these words in the title, in what was said, or in a speaker's name, newest
/// first. A blank query gives all of them.
pub fn search(db: &Database, query: &str) -> Result<Vec<Meeting>> {
    let query = query.trim();
    if query.is_empty() {
        return list(db);
    }
    let like = history::like_pattern(query);
    let mut statement = db.connection().prepare_cached(&format!(
        "SELECT {COLUMNS} FROM meeting WHERE hushpen_fold(title) LIKE ?1 ESCAPE '\\'
         OR EXISTS (SELECT 1 FROM meeting_turn
                    WHERE meeting_id = meeting.id AND hushpen_fold(text) LIKE ?1 ESCAPE '\\')
         OR EXISTS (SELECT 1 FROM meeting_speaker
                    WHERE meeting_id = meeting.id AND hushpen_fold(name) LIKE ?1 ESCAPE '\\')
         ORDER BY started_at DESC, id DESC"
    ))?;
    let found = statement
        .query_map([like], read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

pub fn turns(db: &Database, id: &str) -> Result<Vec<Turn>> {
    let mut statement = db.connection().prepare_cached(
        "SELECT start_ms, end_ms, speaker, text FROM meeting_turn WHERE meeting_id = ?1 ORDER BY idx",
    )?;
    let turns = statement
        .query_map([id], |row| {
            Ok(Turn {
                start_ms: row.get(0)?,
                end_ms: row.get(1)?,
                speaker: row.get(2)?,
                text: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(turns)
}

pub fn speakers(db: &Database, id: &str) -> Result<Vec<Speaker>> {
    let mut statement = db.connection().prepare_cached(
        "SELECT speaker, label, name FROM meeting_speaker WHERE meeting_id = ?1 ORDER BY speaker",
    )?;
    let speakers = statement
        .query_map([id], |row| {
            Ok(Speaker {
                speaker: row.get(0)?,
                label: row.get(1)?,
                name: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(speakers)
}

/// Replaces who said what and marks the meeting ready. A name the user gave a speaker stays
/// with that number, so a second pass never undoes it.
pub fn write_down(db: &Database, id: &str, turns: &[Turn], labels: &[(i64, String)]) -> Result<()> {
    ensure_writable(db)?;
    in_savepoint(db, |conn| {
        let changed = conn.execute(
            "UPDATE meeting SET state = 'ready', error = NULL WHERE id = ?1",
            [id],
        )?;
        if changed == 0 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        conn.execute("DELETE FROM meeting_turn WHERE meeting_id = ?1", [id])?;
        conn.execute(
            "DELETE FROM meeting_speaker WHERE meeting_id = ?1 AND name IS NULL",
            [id],
        )?;
        let mut speaker = conn.prepare_cached(
            "INSERT INTO meeting_speaker (meeting_id, speaker, label) VALUES (?1, ?2, ?3)
             ON CONFLICT(meeting_id, speaker) DO UPDATE SET label = ?3",
        )?;
        for (number, label) in labels {
            speaker.execute(params![id, number, label])?;
        }
        let mut insert = conn.prepare_cached(
            "INSERT INTO meeting_turn (meeting_id, idx, start_ms, end_ms, speaker, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (n, turn) in turns.iter().enumerate() {
            insert.execute(params![
                id,
                n as i64,
                turn.start_ms,
                turn.end_ms,
                turn.speaker,
                turn.text
            ])?;
        }
        Ok(())
    })
}

/// Names a speaker. A blank name goes back to the label. Giving two speakers one name makes
/// them one person, which is how a voice that was split in two is put together.
pub fn name_speaker(db: &Database, id: &str, speaker: i64, name: &str) -> Result<()> {
    ensure_writable(db)?;
    let name = clean_name(name);
    in_savepoint(db, |conn| {
        let twin: Option<i64> = conn
            .query_row(
                "SELECT speaker FROM meeting_speaker WHERE meeting_id = ?1 AND speaker <> ?2
                 AND name = ?3 COLLATE NOCASE",
                params![id, speaker, name],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(twin) = twin {
            conn.execute(
                "UPDATE meeting_turn SET speaker = ?3 WHERE meeting_id = ?1 AND speaker = ?2",
                params![id, speaker, twin],
            )?;
            return conn.execute(
                "DELETE FROM meeting_speaker WHERE meeting_id = ?1 AND speaker = ?2",
                params![id, speaker],
            );
        }
        let changed = conn.execute(
            "UPDATE meeting_speaker SET name = ?3 WHERE meeting_id = ?1 AND speaker = ?2",
            params![id, speaker, name],
        )?;
        if changed == 0 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        Ok(changed)
    })?;
    Ok(())
}

pub fn rename(db: &Database, id: &str, title: &str) -> Result<()> {
    ensure_writable(db)?;
    if let Some(title) = clean_name(title) {
        db.connection().execute(
            "UPDATE meeting SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
    }
    Ok(())
}

/// Removes a meeting with its sound. The files go first, so a file that cannot be removed
/// keeps its row and can be tried again.
pub fn delete(db: &Database, root: &Path, id: &str) -> Result<bool> {
    ensure_writable(db)?;
    let Some(meeting) = get(db, id)? else {
        return Ok(false);
    };
    remove_files(root, &meeting)?;
    db.connection()
        .execute("DELETE FROM meeting WHERE id = ?1", [id])?;
    Ok(true)
}

fn remove_files(root: &Path, meeting: &Meeting) -> Result<()> {
    for path in [&meeting.mic_path, &meeting.system_path]
        .into_iter()
        .flatten()
    {
        let relative = Path::new(path);
        // The path comes from a file the user can edit, so it never leaves the data folder.
        if !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(Error::io(
                format!(
                    "the sound path of meeting {} leaves the data folder",
                    meeting.id
                ),
                io::Error::from(io::ErrorKind::InvalidInput),
            ));
        }
        match fs::remove_file(root.join(relative)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(Error::io(format!("could not remove {path}"), error));
            }
            _ => {}
        }
    }
    Ok(())
}

/// How long the sound of a finished meeting stays. Its words stay for good.
pub const SOUND_DAYS: i64 = 7;
/// How much sound stays in all, about 23 hours of calls with both sides.
pub const SOUND_BYTES: u64 = 5 * 1024 * 1024 * 1024;

/// Removes the sound of finished meetings older than [`SOUND_DAYS`], and of the oldest ones
/// while all of it together is over `most` bytes. Returns how many lost theirs.
pub fn sweep(db: &Database, root: &Path, now: i64, most: u64) -> Result<usize> {
    let cutoff = now - SOUND_DAYS * crate::retention::DAY_MS;
    let mut removed = 0;
    let mut kept = 0;
    // The newest comes first, so the oldest are the ones over the limit.
    for mut meeting in list(db)? {
        let old = meeting.started_at + meeting.duration_ms < cutoff;
        let has_sound = meeting.mic_path.is_some() || meeting.system_path.is_some();
        kept += [&meeting.mic_path, &meeting.system_path]
            .into_iter()
            .flatten()
            .filter_map(|path| fs::metadata(root.join(path)).ok())
            .map(|file| file.len())
            .sum::<u64>();
        if !(old || kept > most) || !has_sound || meeting.state != State::Ready {
            continue;
        }
        // A file that a player holds open must not keep the sound of every older meeting.
        if let Err(error) = remove_files(root, &meeting) {
            log::warn!("MEETING_SOUND_KEPT {error}");
            continue;
        }
        (meeting.mic_path, meeting.system_path) = (None, None);
        save(db, &meeting)?;
        removed += 1;
    }
    Ok(removed)
}

/// Meetings that a crash or a power cut left in the middle: their files hold the sound up to
/// then, so they wait to be written down.
pub fn recover(db: &Database) -> Result<usize> {
    if db.read_only() {
        return Ok(0);
    }
    Ok(db.connection().execute(
        "UPDATE meeting SET state = 'waiting' WHERE state = 'recording'",
        [],
    )?)
}

/// A new meeting with the paths its files get.
pub fn begin(app: Option<&str>, title: &str, system: bool, now: i64) -> Meeting {
    let id = history::new_id(u64::try_from(now).unwrap_or(0));
    Meeting {
        app: app.map(str::to_owned),
        title: title.to_owned(),
        started_at: now,
        duration_ms: 0,
        state: State::Recording,
        error: None,
        mic_path: Some(format!("meetings/{id}-you.wav")),
        system_path: system.then(|| format!("meetings/{id}-them.wav")),
        id,
    }
}
