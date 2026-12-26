//! The phone's dictation history in the shared `history.db`. Sync is opt-in.
//!
//! The shared table has no column for "took" (the seconds from the end of speech to the text),
//! so the phone keeps it in a small table of its own that goes with the row.

mod sync;
pub use sync::{SyncCursor, SyncNote, SyncReport};

use crate::{MobileError, lock};
use hushpen_core::export::{self, Format, Item};
use hushpen_store::db::Database;
use hushpen_store::history::{self, Cursor, Row};
use rusqlite::params;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const PHONE_RUN: &str = "CREATE TABLE IF NOT EXISTS phone_run (
  id TEXT PRIMARY KEY REFERENCES transcript(id) ON DELETE CASCADE,
  took_ms INTEGER NOT NULL
)";

/// A finished dictation to keep.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NewHistoryEntry {
    pub created_ms: i64,
    pub spoken_ms: u64,
    pub took_ms: u64,
    /// The speech engine's words, before cleanup. Empty when unknown.
    pub raw_text: String,
    pub text: String,
    pub model_id: String,
    pub language: String,
    /// The cleanup outcome key: `used`, `off`, `unavailable`, `error`, or `guard_rejected`.
    pub cleanup: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryEntry {
    pub id: String,
    pub created_ms: i64,
    pub text: String,
    pub raw_text: String,
    pub spoken_ms: u64,
    pub took_ms: u64,
    pub words: u32,
    pub model_id: String,
    pub language: String,
    pub cleanup: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryCursor {
    pub created_ms: i64,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    /// `None` on the last page.
    pub next: Option<HistoryCursor>,
}

/// One dictation for the numbers: when, how many words, how long the speech was, and where it ran.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryActivity {
    pub created_ms: i64,
    pub words: u32,
    pub spoken_ms: u64,
    /// Empty for this phone, else the name of the device that made the text.
    pub device: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryTotals {
    pub words: u64,
    pub dictations: u64,
    pub spoken_ms: u64,
}

struct Resume {
    query: String,
    offset: u32,
    cursor: Cursor,
}

#[derive(uniffi::Object)]
pub struct History {
    pub(crate) data: PathBuf,
    db: Mutex<Database>,
    resume: Mutex<Option<Resume>>,
}

const PAGE_SIZE: usize = 500;

fn words(text: &str) -> u32 {
    u32::try_from(text.split_whitespace().count()).unwrap_or(u32::MAX)
}

fn non_empty(text: &str) -> Option<String> {
    Some(text.to_owned()).filter(|text| !text.is_empty())
}

fn entry_of(row: Row, took_ms: i64) -> HistoryEntry {
    let text = row.final_text.unwrap_or_default();
    HistoryEntry {
        id: row.id,
        created_ms: row.created_at,
        words: words(&text),
        text,
        raw_text: row.raw_text.unwrap_or_default(),
        spoken_ms: row.duration_ms.max(0).cast_unsigned(),
        took_ms: took_ms.max(0).cast_unsigned(),
        model_id: row.model_id.unwrap_or_default(),
        language: row.language_detected.unwrap_or_default(),
        cleanup: row.llm_outcome.unwrap_or_default(),
    }
}

#[uniffi::export]
impl History {
    /// Opens `history/history.db` in the phone data folder, making it when it is new.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data_dir);
        if !data.is_absolute() {
            return Err(MobileError::invalid("data folder must be absolute"));
        }
        let db = Database::open(&data.join("history/history.db")).map_err(MobileError::failed)?;
        // Deleted dictations are zeroed in the file, not just marked free.
        db.connection()
            .pragma_update(None, "secure_delete", "ON")
            .map_err(MobileError::failed)?;
        db.connection()
            .execute_batch(PHONE_RUN)
            .map_err(MobileError::failed)?;
        Ok(Arc::new(Self {
            data,
            db: Mutex::new(db),
            resume: Mutex::new(None),
        }))
    }

    /// Keeps one finished dictation and returns its id. Text with no words is not kept.
    pub fn save(&self, entry: NewHistoryEntry) -> Result<String, MobileError> {
        if entry.text.trim().is_empty() {
            return Err(MobileError::invalid("there is no text to keep"));
        }
        let id = history::new_id(entry.created_ms.max(0).cast_unsigned());
        let row = Row {
            id: id.clone(),
            created_at: entry.created_ms,
            kind: "dictation".into(),
            status: "completed".into(),
            duration_ms: i64::try_from(entry.spoken_ms).unwrap_or(i64::MAX),
            model_id: non_empty(&entry.model_id),
            language_detected: non_empty(&entry.language),
            raw_text: non_empty(&entry.raw_text),
            final_text: Some(entry.text),
            llm_outcome: non_empty(&entry.cleanup),
            ..Row::default()
        };
        let db = lock(&self.db);
        history::save(&db, &row, &[]).map_err(MobileError::failed)?;
        db.connection()
            .execute(
                "INSERT INTO phone_run (id, took_ms) VALUES (?1, ?2)",
                params![id, i64::try_from(entry.took_ms).unwrap_or(i64::MAX)],
            )
            .map_err(MobileError::failed)?;
        Ok(id)
    }

    /// Up to `limit` entries, newest first. A blank `query` lists all of them.
    pub fn page(
        &self,
        query: String,
        after: Option<HistoryCursor>,
        limit: u32,
    ) -> Result<HistoryPage, MobileError> {
        let db = lock(&self.db);
        let after = after.map(|cursor| Cursor {
            created_at: cursor.created_ms,
            id: cursor.id,
        });
        let (entries, next) = read_entries(&db, &query, after, 0, limit)?;
        Ok(HistoryPage {
            entries,
            next: next.map(|cursor| HistoryCursor {
                created_ms: cursor.created_at,
                id: cursor.id,
            }),
        })
    }

    pub fn list(
        &self,
        query: String,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<HistoryEntry>, MobileError> {
        let db = lock(&self.db);
        let limit = limit.max(1);
        let resumed = lock(&self.resume)
            .take()
            .filter(|resume| offset > 0 && resume.offset == offset && resume.query == query);
        let (after, skip) = match resumed {
            Some(resume) => (Some(resume.cursor), 0),
            None => (None, offset as usize),
        };
        let (entries, next) = read_entries(&db, &query, after, skip, limit)?;
        if let (Some(cursor), Some(offset)) = (next, offset.checked_add(limit)) {
            *lock(&self.resume) = Some(Resume {
                query,
                offset,
                cursor,
            });
        }
        Ok(entries)
    }

    pub fn last_text(&self) -> Result<Option<String>, MobileError> {
        Ok(history::newest(&lock(&self.db))
            .map_err(MobileError::failed)?
            .and_then(|row| row.final_text))
    }

    pub fn totals(&self, since_ms: i64) -> Result<HistoryTotals, MobileError> {
        let rows = self.activity(since_ms)?;
        Ok(HistoryTotals {
            words: rows.iter().map(|row| u64::from(row.words)).sum(),
            dictations: rows.len() as u64,
            spoken_ms: rows
                .iter()
                .fold(0u64, |sum, row| sum.saturating_add(row.spoken_ms)),
        })
    }

    pub fn delete_many(&self, ids: Vec<String>) -> Result<(), MobileError> {
        let db = lock(&self.db);
        *lock(&self.resume) = None;
        for id in ids {
            history::delete(&db, &id).map_err(MobileError::failed)?;
        }
        Ok(())
    }

    pub fn export(&self, format: String, path: String) -> Result<u32, MobileError> {
        let db = lock(&self.db);
        let mut rows = Vec::new();
        let mut after = None;
        loop {
            let page =
                history::page(&db, "", after.as_ref(), PAGE_SIZE).map_err(MobileError::failed)?;
            rows.extend(page.rows);
            match page.next {
                Some(cursor) => after = Some(cursor),
                None => break,
            }
        }
        let count = u32::try_from(rows.len()).unwrap_or(u32::MAX);
        let text = match format.as_str() {
            "csv" => csv(&rows),
            "txt" | "json" => {
                let format = Format::from_key(&format)
                    .ok_or_else(|| MobileError::invalid("unknown export format"))?;
                export::render(format, &rows.into_iter().map(item_of).collect::<Vec<_>>())
            }
            _ => return Err(MobileError::invalid("unknown export format")),
        };
        std::fs::write(path, text).map_err(MobileError::failed)?;
        Ok(count)
    }

    pub fn get(&self, id: String) -> Result<Option<HistoryEntry>, MobileError> {
        let db = lock(&self.db);
        let Some(row) = history::get(&db, &id).map_err(MobileError::failed)? else {
            return Ok(None);
        };
        let took = took_ms(&db, &id)?;
        Ok(Some(entry_of(row, took)))
    }

    /// Every finished dictation since `since_ms`, oldest first, for the numbers.
    pub fn activity(&self, since_ms: i64) -> Result<Vec<HistoryActivity>, MobileError> {
        let db = lock(&self.db);
        let mut statement = db
            .connection()
            .prepare(
                "SELECT created_at, final_text, duration_ms, source_name FROM transcript \
                 WHERE status = 'completed' AND kind = 'dictation' AND created_at >= ?1 \
                 ORDER BY created_at",
            )
            .map_err(MobileError::failed)?;
        statement
            .query_map([since_ms], |row| {
                let text: Option<String> = row.get(1)?;
                let spoken: i64 = row.get(2)?;
                Ok(HistoryActivity {
                    created_ms: row.get(0)?,
                    words: words(&text.unwrap_or_default()),
                    spoken_ms: spoken.max(0).cast_unsigned(),
                    device: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                })
            })
            .map_err(MobileError::failed)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(MobileError::failed)
    }

    /// Removes one entry. An id that is gone is not an error.
    pub fn delete(&self, id: String) -> Result<(), MobileError> {
        history::delete(&lock(&self.db), &id)
            .map(drop)
            .map_err(MobileError::failed)
    }

    pub fn compact(&self) -> Result<(), MobileError> {
        lock(&self.db)
            .connection()
            .execute_batch("VACUUM")
            .map_err(MobileError::failed)
    }

    pub fn clear(&self) -> Result<(), MobileError> {
        *lock(&self.resume) = None;
        history::clear(&lock(&self.db))
            .map(drop)
            .map_err(MobileError::failed)
    }

    /// Removes entries made before `before_ms`, for "Keep History".
    pub fn prune(&self, before_ms: i64) -> Result<(), MobileError> {
        let db = lock(&self.db);
        if db.read_only() || db.is_locked_read_only() {
            return Err(MobileError::failed("the history database is read-only"));
        }
        db.connection()
            .execute("DELETE FROM transcript WHERE created_at < ?1", [before_ms])
            .map(drop)
            .map_err(MobileError::failed)
    }
}

// Both numbers come from the phone. Never allocate for the requested count or add
// the full offset and limit together on a 32-bit device.
fn read_entries(
    db: &Database,
    query: &str,
    mut after: Option<Cursor>,
    mut skip: usize,
    limit: u32,
) -> Result<(Vec<HistoryEntry>, Option<Cursor>), MobileError> {
    let limit = limit.max(1) as usize;
    let mut entries = Vec::new();
    loop {
        let count = skip.saturating_add(limit - entries.len()).min(PAGE_SIZE);
        let page = history::page(db, query, after.as_ref(), count).map_err(MobileError::failed)?;
        let skipped = skip.min(page.rows.len());
        skip -= skipped;
        for row in page.rows.into_iter().skip(skipped) {
            let took = took_ms(db, &row.id)?;
            entries.push(entry_of(row, took));
        }
        after = page.next;
        if after.is_none() || entries.len() == limit {
            return Ok((entries, after));
        }
    }
}

fn item_of(row: Row) -> Item {
    Item {
        id: row.id,
        created_at_ms: row.created_at,
        kind: row.kind,
        status: row.status,
        error_code: row.error_code,
        duration_ms: row.duration_ms,
        model_id: row.model_id,
        language_requested: row.language_requested,
        language_detected: row.language_detected,
        target_app: row.target_app,
        raw_text: row.raw_text,
        final_text: row.final_text,
        segments: Vec::new(),
    }
}

fn csv_cell(text: &str) -> String {
    let guarded = match text.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{text}"),
        _ => text.to_owned(),
    };
    format!("\"{}\"", guarded.replace('"', "\"\""))
}

fn csv(rows: &[Row]) -> String {
    let mut out = String::from("created,text,raw,spoken_ms,words,model,language\r\n");
    for row in rows.iter().rev() {
        let text = row.final_text.as_deref().unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\r\n",
            export::iso_utc(row.created_at),
            csv_cell(text),
            csv_cell(row.raw_text.as_deref().unwrap_or_default()),
            row.duration_ms.max(0),
            words(text),
            csv_cell(row.model_id.as_deref().unwrap_or_default()),
            csv_cell(row.language_detected.as_deref().unwrap_or_default()),
        ));
    }
    out
}

fn took_ms(db: &Database, id: &str) -> Result<i64, MobileError> {
    match db
        .connection()
        .query_row("SELECT took_ms FROM phone_run WHERE id = ?1", [id], |row| {
            row.get(0)
        }) {
        Ok(value) => Ok(value),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(0),
        Err(error) => Err(MobileError::failed(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(created_ms: i64, text: &str, took_ms: u64) -> NewHistoryEntry {
        NewHistoryEntry {
            created_ms,
            spoken_ms: 7_000,
            took_ms,
            raw_text: "raw words".into(),
            text: text.into(),
            model_id: "parakeet".into(),
            language: "en".into(),
            cleanup: "used".into(),
        }
    }

    #[test]
    fn sync_resets_paging_even_if_a_push_fails_after_import() {
        use hushpen_core::sync::{GroupKey, relay::Memory};

        let dir = tempfile::tempdir().unwrap();
        let open =
            |name: &str| History::new(dir.path().join(name).to_str().unwrap().into()).unwrap();
        let (a, b) = (open("a"), open("b"));
        let key = GroupKey::generate().unwrap();
        let mut relay = Memory::default();
        a.save(entry(3, "new", 1)).unwrap();
        a.run_sync(&key, &mut relay).unwrap();
        b.save(entry(1, "old", 1)).unwrap();
        b.save(entry(2, "middle", 1)).unwrap();
        assert_eq!(b.list(String::new(), 1, 0).unwrap()[0].text, "middle");
        assert!(lock(&b.resume).is_some());
        relay.room = Some(0);
        let error = b.run_sync(&key, &mut relay).unwrap_err();
        assert!(error.to_string().contains("no room"));
        assert_eq!(b.list(String::new(), 1, 1).unwrap()[0].text, "middle");
        relay.room = None;
        let report = b.run_sync(&key, &mut relay).unwrap();
        assert_eq!((report.received, report.sent), (0, 1));
    }

    #[test]
    fn native_edits_relay_once_and_deletions_survive_reconnect() {
        use hushpen_core::sync::{GroupKey, relay::Memory};

        let dir = tempfile::tempdir().unwrap();
        let open =
            |name: &str| History::new(dir.path().join(name).to_str().unwrap().into()).unwrap();
        let (ios, android) = (open("ios"), open("android"));
        let key = GroupKey::generate().unwrap();
        let mut relay = Memory::default();
        let mut note = SyncNote {
            id: "5FAE39FE-E24B-475C-8580-9EC3AD994E35".into(),
            title: String::new(),
            body: "First".into(),
            created_ms: 10,
            updated_ms: 11,
        };
        ios.sync_save_note(note.clone()).unwrap();
        let id = ios.save(entry(10, "history", 1)).unwrap();
        ios.run_sync(&key, &mut relay).unwrap();
        assert_eq!(android.run_sync(&key, &mut relay).unwrap().received, 2);
        assert_eq!(android.sync_notes().unwrap(), [note.clone()]);
        note.title = "Edited".into();
        note.body = "Two\n\nparagraphs".into();
        note.updated_ms = 12;
        android.sync_save_note(note.clone()).unwrap();
        android.delete(id).unwrap();
        android.run_sync(&key, &mut relay).unwrap();
        assert_eq!(ios.run_sync(&key, &mut relay).unwrap().received, 2);
        assert!(ios.last_text().unwrap().is_none());
        assert_eq!(ios.sync_notes().unwrap(), [note.clone()]);
        note.updated_ms = 13;
        ios.sync_save_note(note.clone()).unwrap();
        assert_eq!(ios.sync_notes().unwrap()[0].updated_ms, 12);
        ios.sync_delete_note(note.id).unwrap();
        ios.run_sync(&key, &mut relay).unwrap();
        drop(android);
        let android = open("android");
        assert_eq!(android.run_sync(&key, &mut relay).unwrap().received, 1);
        assert!(android.sync_notes().unwrap().is_empty());
        assert_eq!(android.run_sync(&key, &mut relay).unwrap().received, 0);
    }

    #[test]
    fn phone_sync_round_trips_notes_history_edits_and_deletions() {
        let dir = tempfile::tempdir().unwrap();
        let open =
            |name: &str| History::new(dir.path().join(name).to_str().unwrap().into()).unwrap();
        let (a, b) = (open("a"), open("b"));
        let key = vec![77; 32];
        let id = a.save(entry(1000, "phone dictation", 123)).unwrap();
        let note = SyncNote {
            id: id.clone(),
            title: "title".into(),
            body: "body".into(),
            created_ms: 1000,
            updated_ms: 1000,
        };
        a.sync_save_note(note.clone()).unwrap();
        assert!(a.sync_export(vec![0; 31], None).is_err());
        let source = a.sync_id().unwrap();
        let page = a.sync_export(key.clone(), None).unwrap();
        assert!(b.sync_apply(vec![22; 32], page.clone()).is_err());
        assert!(b.sync_cursor(source.clone()).unwrap().is_none());
        assert_eq!(b.sync_apply(key.clone(), page.clone()).unwrap(), 2);
        assert_eq!(b.sync_apply(key.clone(), page).unwrap(), 0);
        assert_eq!(b.sync_notes().unwrap(), std::slice::from_ref(&note));
        assert_eq!(b.last_text().unwrap().as_deref(), Some("phone dictation"));
        let edit = SyncNote {
            title: "edited".into(),
            updated_ms: 1001,
            ..note
        };
        b.sync_save_note(edit.clone()).unwrap();
        a.sync_apply(key.clone(), b.sync_export(key.clone(), None).unwrap())
            .unwrap();
        assert_eq!(a.sync_notes().unwrap(), [edit]);
        assert_eq!(a.list(String::new(), 1, 0).unwrap()[0].took_ms, 123);
        a.sync_delete_note(id).unwrap();
        a.prune(1001).unwrap();
        drop(b);
        let b = open("b");
        let cursor = b.sync_cursor(source).unwrap().unwrap();
        let page = a.sync_export(key.clone(), Some(cursor)).unwrap();
        assert_eq!(b.sync_apply(key, page).unwrap(), 2);
        assert!(b.sync_notes().unwrap().is_empty());
        assert!(b.last_text().unwrap().is_none());
    }

    #[test]
    fn history_handles_extreme_phone_counts_and_durations() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(dir.path().to_str().unwrap().into()).unwrap();
        for at in 1..=3 {
            let mut row = entry(at, "a", 0);
            row.spoken_ms = u64::MAX;
            history.save(row).unwrap();
        }
        assert_eq!(history.totals(0).unwrap().spoken_ms, u64::MAX);
        assert_eq!(history.list(String::new(), u32::MAX, 1).unwrap().len(), 2);
        assert!(
            history
                .list(String::new(), u32::MAX, u32::MAX)
                .unwrap()
                .is_empty()
        );
        let all = history.page(String::new(), None, u32::MAX).unwrap();
        assert_eq!(all.entries.len(), 3);
        assert!(all.next.is_none());
    }

    #[test]
    fn it_keeps_pages_counts_and_removes_dictations() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(dir.path().to_str().unwrap().into()).unwrap();
        let wipes: i64 = lock(&history.db)
            .connection()
            .query_row("PRAGMA secure_delete", [], |row| row.get(0))
            .unwrap();
        assert_eq!(wipes, 1);
        let first = history.save(entry(1_000, "one two three", 1_400)).unwrap();
        history.save(entry(2_000, "four five", 900)).unwrap();
        history.save(entry(3_000, "six", 500)).unwrap();
        assert!(history.save(entry(4_000, "  ", 0)).is_err());

        let page = history.page(String::new(), None, 2).unwrap();
        let texts: Vec<_> = page.entries.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["six", "four five"]);
        let rest = history.page(String::new(), page.next, 2).unwrap();
        assert_eq!(rest.entries.len(), 1);
        assert!(rest.next.is_none());
        let found = &rest.entries[0];
        assert_eq!(
            (
                found.words,
                found.spoken_ms,
                found.took_ms,
                found.raw_text.as_str()
            ),
            (3, 7_000, 1_400, "raw words")
        );
        assert_eq!(
            history.page("two".into(), None, 10).unwrap().entries.len(),
            1
        );

        let activity = history.activity(1_500).unwrap();
        assert_eq!(
            activity
                .iter()
                .map(|a| (a.words, a.device.as_str()))
                .collect::<Vec<_>>(),
            [(2, ""), (1, "")]
        );

        history.delete(first.clone()).unwrap();
        assert!(history.get(first).unwrap().is_none());
        history.prune(3_000).unwrap();
        assert_eq!(
            history.page(String::new(), None, 10).unwrap().entries.len(),
            1
        );
        history.clear().unwrap();
        assert!(
            history
                .page(String::new(), None, 10)
                .unwrap()
                .entries
                .is_empty()
        );
        let reopened = History::new(dir.path().to_str().unwrap().into()).unwrap();
        assert!(reopened.activity(0).unwrap().is_empty());
    }

    #[test]
    fn it_lists_by_offset_searches_totals_and_exports() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(dir.path().to_str().unwrap().into()).unwrap();
        for at in 1..=7 {
            let text = if at == 4 {
                "=sum(a) said \"four\"".to_owned()
            } else {
                format!("note number {at}")
            };
            history.save(entry(at * 1_000, &text, 100)).unwrap();
        }
        let texts = |query: &str, limit, offset| {
            history
                .list(query.into(), limit, offset)
                .unwrap()
                .into_iter()
                .map(|entry| entry.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(texts("", 2, 0), ["note number 7", "note number 6"]);
        assert!(lock(&history.resume).is_some());
        assert_eq!(texts("", 2, 2), ["note number 5", "=sum(a) said \"four\""]);
        assert_eq!(texts("", 3, 5), ["note number 2", "note number 1"]);
        assert!(lock(&history.resume).is_none());
        assert_eq!(texts("", 2, 5), ["note number 2", "note number 1"]);
        assert_eq!(texts("number", 10, 0).len(), 6);
        assert_eq!(texts("number", 10, 4), ["note number 2", "note number 1"]);
        assert!(texts("absent", 10, 0).is_empty());
        assert_eq!(
            history.last_text().unwrap().as_deref(),
            Some("note number 7")
        );
        assert_eq!(
            history.totals(6_000).unwrap(),
            HistoryTotals {
                words: 6,
                dictations: 2,
                spoken_ms: 14_000
            }
        );

        let file = |format: &str| {
            let path = dir.path().join(format!("out.{format}"));
            let count = history
                .export(format.into(), path.to_str().unwrap().into())
                .unwrap();
            assert_eq!(count, 7);
            std::fs::read_to_string(path).unwrap()
        };
        assert!(file("txt").starts_with("note number 1\n\nnote number 2\n\n"));
        let csv = file("csv");
        let lines: Vec<_> = csv.split("\r\n").collect();
        assert_eq!(lines[0], "created,text,raw,spoken_ms,words,model,language");
        assert_eq!(
            lines[1],
            "1970-01-01T00:00:01.000Z,\"note number 1\",\"raw words\",7000,3,\"parakeet\",\"en\""
        );
        assert!(lines[4].contains("\"'=sum(a) said \"\"four\"\"\""));
        let json: serde_json::Value = serde_json::from_str(&file("json")).unwrap();
        assert!(json.to_string().contains("note number 7"));
        assert!(history.export("pdf".into(), "/nowhere".into()).is_err());

        let ids: Vec<_> = history
            .list(String::new(), 3, 0)
            .unwrap()
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        history.delete_many(ids).unwrap();
        history.compact().unwrap();
        assert_eq!(texts("", 10, 0).len(), 4);
        assert_eq!(history.totals(0).unwrap().dictations, 4);
    }
}
