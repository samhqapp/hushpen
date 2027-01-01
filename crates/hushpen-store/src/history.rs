//! The dictation history in the `transcript` and `segment` tables of the history database.
//!
//! A page is 50 rows by the callers' choice, newest first. The cursor is the `(created_at, id)`
//! of the last row of the page before, so a page never repeats or skips a row, also while rows
//! arrive at the top. Search uses the trigram index for queries of 3 characters or more and a
//! `LIKE` scan below that, because a trigram index cannot hold less than a trigram.

use crate::db::Database;
use crate::{Error, Result, time};
use hushpen_core::dictionary::{search_fold, search_len};
use rusqlite::types::Value;
use rusqlite::{OptionalExtension as _, Row as SqlRow, params, params_from_iter};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher as _, Hasher as _};
use std::io;

const COLUMNS: &str = "id, created_at, kind, status, error_code, duration_ms, model_id, \
    language_requested, language_detected, prompt, raw_text, rule_text, llm_text, llm_outcome, \
    final_text, instruction, insert_outcome, target_app, source_name, audio_path, audio_removed_at, \
    transcribe_ms, cleanup_ms, network_ms, process_ms, stages, facts";

/// Where a step ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// This computer.
    Here,
    /// Another computer of the user, over the network.
    Device,
    /// The AI server the user entered.
    Server,
}

/// How a microphone is connected. Never which one it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MicKind {
    BuiltIn,
    Usb,
    Bluetooth,
    Other,
}

/// What ran for one transcript, for the Details of History. A fact that is not known is left
/// out. It stays in this database: sync leaves the column out.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Facts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speech_on: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleanup_on: Option<Place>,
    /// The catalog id of a cleanup model that ran here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleanup_model: Option<String>,
    /// The speech model ran on the graphics chip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<bool>,
    /// The speech model was in memory when the recording stopped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_memory: Option<bool>,
    /// How long the speech model took to load, when it loaded for this transcript.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<MicKind>,
    /// How far a read aloud was heard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<ReadPlace>,
}

/// Where a read aloud stopped, and what it takes to go on from there. It is part of the facts of
/// its row, so it goes away with the row.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReadPlace {
    pub at_ms: u64,
    /// The length of the read, an estimate while its sound is still being made.
    pub total_ms: u64,
    /// The name of the file the text came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The id of the voice, or nothing when more than one voice read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// The speed in percent.
    pub speed: u16,
    /// The parts of the text that were spoken one by one: where each starts and ends, in bytes,
    /// and when its sound ends.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<(usize, usize, u64)>,
}

impl Facts {
    fn json(facts: Option<&Self>) -> Option<String> {
        serde_json::to_string(facts?).ok()
    }
}

/// One `transcript` row.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub id: String,
    /// Unix milliseconds.
    pub created_at: i64,
    pub kind: String,
    pub status: String,
    pub error_code: Option<String>,
    pub duration_ms: i64,
    pub transcribe_ms: Option<i64>,
    pub cleanup_ms: Option<i64>,
    pub network_ms: Option<i64>,
    pub process_ms: Option<i64>,
    /// Milliseconds after Stop for each step, such as `flushed=40 speech=210 ... field=530`.
    pub stages: Option<String>,
    pub model_id: Option<String>,
    pub language_requested: Option<String>,
    pub language_detected: Option<String>,
    pub prompt: Option<String>,
    pub raw_text: Option<String>,
    pub rule_text: Option<String>,
    pub llm_text: Option<String>,
    pub llm_outcome: Option<String>,
    pub final_text: Option<String>,
    pub instruction: Option<String>,
    pub insert_outcome: Option<String>,
    pub target_app: Option<String>,
    pub source_name: Option<String>,
    /// Relative to the data folder, a recording or its compact archive.
    #[serde(skip)]
    pub audio_path: Option<String>,
    #[serde(skip)]
    pub audio_removed_at: Option<i64>,
    #[serde(skip)]
    pub facts: Option<Facts>,
}

/// One `segment` row: a piece of the text with its time span.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Segment {
    pub idx: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// A row with its segments: what a delete takes out and an undo puts back.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stored {
    pub row: Row,
    pub segments: Vec<Segment>,
}

/// Where the next page starts: after this row in the newest-first order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub created_at: i64,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub rows: Vec<Row>,
    /// `None` on the last page.
    pub next: Option<Cursor>,
}

/// Replacement text and measurements from the same retry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reprocessed {
    pub process_ms: Option<i64>,
    pub transcribe_ms: Option<i64>,
    pub cleanup_ms: Option<i64>,
    pub network_ms: Option<i64>,
    pub llm_text: Option<String>,
    pub llm_outcome: Option<String>,
    pub language_requested: Option<String>,
    pub model_id: Option<String>,
    pub language_detected: Option<String>,
    pub prompt: Option<String>,
    pub raw_text: String,
    pub rule_text: String,
    pub final_text: String,
    pub segments: Vec<Segment>,
    pub facts: Option<Facts>,
}

fn row_of(row: &SqlRow<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: row.get(0)?,
        created_at: row.get(1)?,
        kind: row.get(2)?,
        status: row.get(3)?,
        error_code: row.get(4)?,
        duration_ms: row.get(5)?,
        model_id: row.get(6)?,
        language_requested: row.get(7)?,
        language_detected: row.get(8)?,
        prompt: row.get(9)?,
        raw_text: row.get(10)?,
        rule_text: row.get(11)?,
        llm_text: row.get(12)?,
        llm_outcome: row.get(13)?,
        final_text: row.get(14)?,
        instruction: row.get(15)?,
        insert_outcome: row.get(16)?,
        target_app: row.get(17)?,
        source_name: row.get(18)?,
        audio_path: row.get(19)?,
        audio_removed_at: row.get(20)?,
        transcribe_ms: row.get(21)?,
        cleanup_ms: row.get(22)?,
        network_ms: row.get(23)?,
        process_ms: row.get(24)?,
        stages: row.get(25)?,
        // Facts of a newer version that this one cannot read are not worth losing the row.
        facts: row
            .get::<_, Option<String>>(26)?
            .and_then(|json| serde_json::from_str(&json).ok()),
    })
}

/// A sortable 26-character id: 10 characters of time, 16 of randomness (Crockford base32).
pub fn new_id(unix_ms: u64) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut id = String::with_capacity(26);
    for shift in (0..10).rev() {
        id.push(ALPHABET[((unix_ms >> (shift * 5)) & 31) as usize] as char);
    }
    // `RandomState` is seeded from the operating system, one seed for each value.
    let random = |state: RandomState| {
        let mut hasher = state.build_hasher();
        hasher.write_u64(unix_ms);
        hasher.finish()
    };
    let bits = [random(RandomState::new()), random(RandomState::new())];
    for index in 0..16 {
        let word = bits[index / 8];
        id.push(ALPHABET[((word >> ((index % 8) * 5)) & 31) as usize] as char);
    }
    id
}

pub fn now_ms() -> i64 {
    time::now_unix_ms() as i64
}

/// Fails before any write when the file or its folder is read-only, so a history that cannot
/// be written is reported the same way on every platform and for every user.
pub(crate) fn ensure_writable(db: &Database) -> Result<()> {
    if db.read_only() || db.is_locked_read_only() {
        return Err(Error::io(
            "the history database is read-only",
            io::Error::from(io::ErrorKind::PermissionDenied),
        ));
    }
    Ok(())
}

/// Saves one row and its segments in one step, adds a completed dictation to the total of its
/// day, and counts a completed use of its day. The row is the record: a total that cannot be
/// written is logged, never a lost row.
pub fn save(db: &Database, row: &Row, segments: &[Segment]) -> Result<()> {
    insert_row(db, row, segments)?;
    if let Err(error) = add_to_day(db, row) {
        log::warn!("the daily total was not updated: {error}");
    }
    if let Err(error) = add_use(db, row) {
        log::warn!("the daily use was not updated: {error}");
    }
    Ok(())
}

fn insert_row(db: &Database, row: &Row, segments: &[Segment]) -> Result<()> {
    ensure_writable(db)?;
    in_savepoint(db, |conn| {
        insert(conn, row, false)?;
        insert_segments(conn, &row.id, segments)
    })
}

/// Words in a text: the runs between white space. The daily totals count with it.
pub fn word_count(text: Option<&str>) -> i64 {
    text.map_or(0, |text| text.split_whitespace().count() as i64)
}

fn add_to_day(db: &Database, row: &Row) -> Result<()> {
    let words = word_count(row.final_text.as_deref());
    if row.kind != "dictation" || row.status != "completed" || words == 0 {
        return Ok(());
    }
    update_day(db.connection(), row.created_at, row.duration_ms, 0, words)?;
    Ok(())
}

fn update_day(
    conn: &rusqlite::Connection,
    created: i64,
    duration: i64,
    old: i64,
    new: i64,
) -> rusqlite::Result<()> {
    let count = i64::from(new > 0) - i64::from(old > 0);
    if new != old {
        conn.execute(
            &format!(
                "INSERT INTO daily_total (day, words, dictations, speech_ms)
                      VALUES ({LOCAL_DAY}, ?2, ?3, ?4)
                      ON CONFLICT(day) DO UPDATE SET words = MAX(0, words + ?5),
                      dictations = MAX(0, dictations + ?6), speech_ms = MAX(0, speech_ms + ?7)"
            ),
            params![
                created,
                new,
                i64::from(new > 0),
                duration * i64::from(new > 0),
                new - old,
                count,
                duration * count
            ],
        )?;
    }
    Ok(())
}

/// The totals of one local day. `day` counts days since 1970-01-01 in the system time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayTotal {
    pub day: i64,
    pub words: i64,
    pub dictations: i64,
    pub speech_ms: i64,
}

/// Every day with a dictation, oldest first. Deletes and Clear all leave these alone.
pub fn daily_totals(db: &Database) -> Result<Vec<DayTotal>> {
    let mut statement = db
        .connection()
        .prepare_cached("SELECT day, words, dictations, speech_ms FROM daily_total ORDER BY day")?;
    let days = statement
        .query_map([], |row| {
            Ok(DayTotal {
                day: row.get(0)?,
                words: row.get(1)?,
                dictations: row.get(2)?,
                speech_ms: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(days)
}

/// How many days of use stay for the anonymous usage number, which reports only yesterday.
const USE_DAYS_KEPT: i64 = 7;

const LOCAL_DAY: &str =
    "CAST(julianday(?1 / 1000, 'unixepoch', 'localtime') - 2440587.5 AS INTEGER)";

/// Counts one use on the local day of a completed dictation, file transcription, or read
/// aloud, and marks its model as used. Days older than [`USE_DAYS_KEPT`] are removed.
fn add_use(db: &Database, row: &Row) -> Result<()> {
    let counted = row.status == "completed"
        && match row.kind.as_str() {
            "dictation" => word_count(row.final_text.as_deref()) > 0,
            "import" | "read" => true,
            _ => false,
        };
    if !counted {
        return Ok(());
    }
    let conn = db.connection();
    conn.execute(
        &format!(
            "INSERT INTO daily_use (day, uses) VALUES ({LOCAL_DAY}, 1) \
             ON CONFLICT(day) DO UPDATE SET uses = uses + 1"
        ),
        params![row.created_at],
    )?;
    if let Some(model) = &row.model_id {
        add_day_model(db, row.created_at, model)?;
    }
    for table in ["daily_use", "daily_model"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE day < {LOCAL_DAY} - ?2"),
            params![row.created_at, USE_DAYS_KEPT],
        )?;
    }
    Ok(())
}

/// Marks `model` as used on the local day of `created_at`, such as the cleanup model of a
/// dictation, which its row does not name.
pub fn add_day_model(db: &Database, created_at: i64, model: &str) -> Result<()> {
    db.connection().execute(
        &format!("INSERT OR IGNORE INTO daily_model (day, model) VALUES ({LOCAL_DAY}, ?2)"),
        params![created_at, model],
    )?;
    Ok(())
}

/// The uses of one local day and the ids of the models used, for the usage number.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DayUse {
    pub uses: i64,
    pub models: Vec<String>,
}

/// The use of the local `day` (a [`DayTotal::day`]); zero uses when nothing was used.
pub fn day_use(db: &Database, day: i64) -> Result<DayUse> {
    let conn = db.connection();
    let uses = conn
        .query_row("SELECT uses FROM daily_use WHERE day = ?1", [day], |row| {
            row.get(0)
        })
        .optional()?
        .unwrap_or(0);
    let mut statement =
        conn.prepare_cached("SELECT model FROM daily_model WHERE day = ?1 ORDER BY model")?;
    let models = statement
        .query_map([day], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(DayUse { uses, models })
}

/// Today as a [`DayTotal::day`].
pub fn today(db: &Database) -> Result<i64> {
    Ok(db.connection().query_row(
        "SELECT CAST(julianday('now', 'localtime') - 2440587.5 AS INTEGER)",
        [],
        |row| row.get(0),
    )?)
}

pub(crate) fn in_savepoint<T>(
    db: &Database,
    work: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T>,
) -> Result<T> {
    let conn = db.connection();
    conn.execute_batch("SAVEPOINT history_write")?;
    match work(conn) {
        Ok(value) => {
            conn.execute_batch("RELEASE history_write")?;
            Ok(value)
        }
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK TO history_write; RELEASE history_write");
            Err(error.into())
        }
    }
}

/// Keep local recordings, phone timings and references intact on a remote edit.
/// The caller owns the enclosing transaction.
pub(crate) fn apply_remote(db: &Database, stored: &Stored) -> Result<()> {
    let conn = db.connection();
    insert(conn, &stored.row, true)?;
    conn.execute(
        "DELETE FROM segment WHERE transcript_id = ?1",
        [&stored.row.id],
    )?;
    insert_segments(conn, &stored.row.id, &stored.segments)?;
    Ok(())
}

pub(crate) fn synced_fields() -> impl Iterator<Item = &'static str> {
    COLUMNS
        .split(", ")
        .filter(|key| !matches!(*key, "id" | "audio_path" | "audio_removed_at" | "facts"))
}

fn insert(conn: &rusqlite::Connection, row: &Row, update: bool) -> rusqlite::Result<()> {
    let mut conflict = String::new();
    if update {
        let fields = synced_fields()
            .map(|key| format!("{key}=excluded.{key}"))
            .collect::<Vec<_>>();
        conflict = format!(" ON CONFLICT(id) DO UPDATE SET {}", fields.join(", "));
    }
    conn.execute(
        &format!(
            "INSERT INTO transcript ({COLUMNS}) VALUES \
             (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27){conflict}"
        ),
        params![
            row.id,
            row.created_at,
            row.kind,
            row.status,
            row.error_code,
            row.duration_ms,
            row.model_id,
            row.language_requested,
            row.language_detected,
            row.prompt,
            row.raw_text,
            row.rule_text,
            row.llm_text,
            row.llm_outcome,
            row.final_text,
            row.instruction,
            row.insert_outcome,
            row.target_app,
            row.source_name,
            row.audio_path,
            row.audio_removed_at,
            row.transcribe_ms,
            row.cleanup_ms,
            row.network_ms,
            row.process_ms,
            row.stages,
            Facts::json(row.facts.as_ref()),
        ],
    )?;
    Ok(())
}

fn insert_segments(
    conn: &rusqlite::Connection,
    id: &str,
    segments: &[Segment],
) -> rusqlite::Result<()> {
    let mut statement = conn.prepare_cached(
        "INSERT INTO segment (transcript_id, idx, start_ms, end_ms, text) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for segment in segments {
        statement.execute(params![
            id,
            segment.idx,
            segment.start_ms,
            segment.end_ms,
            segment.text
        ])?;
    }
    Ok(())
}

pub fn get(db: &Database, id: &str) -> Result<Option<Row>> {
    Ok(db
        .connection()
        .query_row(
            &format!("SELECT {COLUMNS} FROM transcript WHERE id = ?1"),
            [id],
            row_of,
        )
        .optional()?)
}

pub fn segments(db: &Database, id: &str) -> Result<Vec<Segment>> {
    let mut statement = db.connection().prepare_cached(
        "SELECT idx, start_ms, end_ms, text FROM segment WHERE transcript_id = ?1 ORDER BY idx",
    )?;
    let rows = statement
        .query_map([id], |row| {
            Ok(Segment {
                idx: row.get(0)?,
                start_ms: row.get(1)?,
                end_ms: row.get(2)?,
                text: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn count(db: &Database) -> Result<i64> {
    Ok(db
        .connection()
        .query_row("SELECT count(*) FROM transcript", [], |row| row.get(0))?)
}

/// A delete or retention sweep during compression must never restore the recording.
pub fn compact_audio(db: &Database, id: &str) -> Result<bool> {
    ensure_writable(db)?;
    Ok(db.connection().execute(
        "UPDATE transcript SET audio_path = ?1 WHERE id = ?2 AND audio_path = ?3",
        params![format!("audio/{id}.m4a"), id, format!("audio/{id}.wav")],
    )? == 1)
}

pub fn latest_dictation_text(db: &Database) -> Result<Option<String>> {
    Ok(db
        .connection()
        .query_row(
            "SELECT final_text FROM transcript WHERE kind = 'dictation' AND status = 'completed'
         AND final_text IS NOT NULL ORDER BY created_at DESC, id DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?)
}

/// The newest row, or `None` for an empty history.
pub fn newest(db: &Database) -> Result<Option<Row>> {
    Ok(db
        .connection()
        .query_row(
            &format!("SELECT {COLUMNS} FROM transcript ORDER BY created_at DESC, id DESC LIMIT 1"),
            [],
            row_of,
        )
        .optional()?)
}

/// The newest texts that were read aloud, up to `limit`, newest first.
pub fn reads(db: &Database, limit: usize) -> Result<Vec<Row>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM transcript WHERE kind = 'read' AND status = 'completed'
         ORDER BY created_at DESC, id DESC LIMIT ?1"
    );
    let mut statement = db.connection().prepare_cached(&sql)?;
    let rows = statement
        .query_map([limit as i64], row_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Keeps how far the read aloud `id` was heard. A row that is gone stays gone.
pub fn keep_read_place(db: &Database, id: &str, place: &ReadPlace) -> Result<()> {
    ensure_writable(db)?;
    let Some(row) = get(db, id)? else {
        return Ok(());
    };
    let facts = Facts {
        read: Some(place.clone()),
        ..row.facts.unwrap_or_default()
    };
    db.connection().execute(
        "UPDATE transcript SET facts = ?2 WHERE id = ?1",
        params![id, Facts::json(Some(&facts))],
    )?;
    Ok(())
}

/// Read a bounded projection on a background thread, without opening a writer
/// or running migrations. Never return source names, paths or original audio.
pub fn agent_results(path: &std::path::Path, query: Option<&str>) -> Result<serde_json::Value> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(std::time::Duration::from_millis(250))?;
    let Some(q) = query else {
        let n: i64 = conn.query_row("SELECT count(*) FROM transcript", [], |r| r.get(0))?;
        return Ok(serde_json::json!({"count":n}));
    };
    if q.trim().chars().count() < 3 {
        return Ok(serde_json::json!({"data":[]}));
    }
    let mut stmt = conn.prepare(
        "SELECT substr(final_text,1,4096),created_at FROM transcript
        WHERE rowid IN (SELECT rowid FROM transcript_fts WHERE transcript_fts MATCH ?1)
        AND final_text IS NOT NULL ORDER BY created_at DESC LIMIT 5",
    )?;
    let phrase = format!("final_text : \"{}\"", q.replace('"', "\"\""));
    let rows = stmt
        .query_map([phrase], |r| {
            Ok(serde_json::json!({"text":r.get::<_,String>(0)?,"created_at":r.get::<_,i64>(1)?}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(serde_json::json!({"data":rows}))
}

/// One page of up to `limit` rows, newest first. A blank `query` lists every row.
pub fn page(db: &Database, query: &str, after: Option<&Cursor>, limit: usize) -> Result<Page> {
    let mut sql = format!("SELECT {COLUMNS} FROM transcript WHERE 1 = 1");
    let mut args: Vec<Value> = Vec::new();
    let query = query.trim();
    if !query.is_empty() {
        if search_len(query) >= 3 {
            sql.push_str(
                " AND rowid IN (SELECT rowid FROM transcript_fts WHERE transcript_fts MATCH ?)",
            );
            args.push(Value::Text(format!("\"{}\"", query.replace('"', "\"\""))));
        } else {
            sql.push_str(
                " AND (hushpen_fold(final_text) LIKE ? ESCAPE '\\'
                 OR hushpen_fold(source_name) LIKE ? ESCAPE '\\')",
            );
            let pattern = Value::Text(like_pattern(query));
            args.push(pattern.clone());
            args.push(pattern);
        }
    }
    if let Some(cursor) = after {
        sql.push_str(" AND (created_at, id) < (?, ?)");
        args.push(Value::Integer(cursor.created_at));
        args.push(Value::Text(cursor.id.clone()));
    }
    sql.push_str(" ORDER BY created_at DESC, id DESC LIMIT ?");
    args.push(Value::Integer(limit as i64 + 1));

    let mut statement = db.connection().prepare_cached(&sql)?;
    let mut rows = statement
        .query_map(params_from_iter(args), row_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let next = (rows.len() > limit).then(|| {
        rows.truncate(limit);
        rows.last().map(|row| Cursor {
            created_at: row.created_at,
            id: row.id.clone(),
        })
    });
    Ok(Page {
        rows,
        next: next.flatten(),
    })
}

pub(crate) fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// "Contains `query`", for a column read through `hushpen_fold`.
pub(crate) fn like_pattern(query: &str) -> String {
    format!("%{}%", escape_like(&search_fold(query)))
}

/// Replaces the text of a row with a new result. The id, time, target app, and audio stay.
pub fn reprocess(db: &Database, id: &str, result: &Reprocessed) -> Result<()> {
    ensure_writable(db)?;
    in_savepoint(db, |conn| {
        let before = conn
            .query_row(
                "SELECT created_at, duration_ms, CASE WHEN status = 'completed' THEN final_text END
             FROM transcript WHERE id = ?1 AND kind = 'dictation'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<String>>(2)?)),
            )
            .optional()?;
        let changed = conn.execute(
            "UPDATE transcript SET status = 'completed', error_code = NULL, model_id = ?2, \
             language_detected = ?3, prompt = ?4, raw_text = ?5, rule_text = ?6, llm_text = ?8, \
             llm_outcome = ?9, final_text = ?7, transcribe_ms = ?10, cleanup_ms = ?11, \
             network_ms = ?12, process_ms = ?13, language_requested = ?14, facts = ?15, stages = NULL \
             WHERE id = ?1",
            params![
                id,
                result.model_id,
                result.language_detected,
                result.prompt,
                result.raw_text,
                result.rule_text,
                result.final_text,
                result.llm_text,
                result.llm_outcome,
                result.transcribe_ms,
                result.cleanup_ms,
                result.network_ms,
                result.process_ms,
                result.language_requested,
                Facts::json(result.facts.as_ref()),
            ],
        )?;
        if changed == 0 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        if let Some((created, duration, old)) = before {
            update_day(
                conn,
                created,
                duration,
                word_count(old.as_deref()),
                word_count(Some(&result.final_text)),
            )?;
        }
        conn.execute("DELETE FROM segment WHERE transcript_id = ?1", [id])?;
        insert_segments(conn, id, &result.segments)
    })
}

/// Makes the rule text the final text of a row whose AI text was used, and marks the outcome
/// `undone`. Returns the rule text, or `None` when the row is missing, was not AI cleaned, or
/// has no rule text. The AI text stays on the row.
pub fn undo_cleanup(db: &Database, id: &str) -> Result<Option<String>> {
    ensure_writable(db)?;
    in_savepoint(db, |conn| {
        let changed = conn.execute(
            "UPDATE transcript SET final_text = rule_text, llm_outcome = 'undone' \
             WHERE id = ?1 AND llm_outcome = 'used' AND rule_text IS NOT NULL AND rule_text != ''",
            [id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        conn.query_row(
            "SELECT final_text FROM transcript WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()
    })
}

/// Sets the final text of a row, such as after a learned word was put in it.
pub fn set_final_text(db: &Database, id: &str, text: &str) -> Result<()> {
    ensure_writable(db)?;
    db.connection().execute(
        "UPDATE transcript SET final_text = ?2 WHERE id = ?1",
        params![id, text],
    )?;
    Ok(())
}

/// Sets what became of the text of a row, such as after a note was typed after all.
pub fn set_insert_outcome(db: &Database, id: &str, outcome: &str) -> Result<()> {
    ensure_writable(db)?;
    db.connection().execute(
        "UPDATE transcript SET insert_outcome = ?2 WHERE id = ?1",
        params![id, outcome],
    )?;
    Ok(())
}

/// Removes a row and its segments and returns them for an undo. `None` when it is not there.
pub fn delete(db: &Database, id: &str) -> Result<Option<Stored>> {
    ensure_writable(db)?;
    let Some(row) = get(db, id)? else {
        return Ok(None);
    };
    let segments = segments(db, id)?;
    in_savepoint(db, |conn| {
        conn.execute("DELETE FROM transcript WHERE id = ?1", [id])
    })?;
    Ok(Some(Stored { row, segments }))
}

/// Puts a deleted row back with its id, time, and segments. Its day already counts it.
pub fn restore(db: &Database, stored: &Stored) -> Result<()> {
    insert_row(db, &stored.row, &stored.segments)
}

/// Removes every row and returns the audio paths they had.
pub fn clear(db: &Database) -> Result<Vec<String>> {
    ensure_writable(db)?;
    let paths = audio_paths(db)?;
    if let Some(dir) = db
        .connection()
        .path()
        .and_then(|path| std::path::Path::new(path).parent())
    {
        crate::agent_log::clear(dir)?;
    }
    in_savepoint(db, |conn| conn.execute("DELETE FROM transcript", []))?;
    Ok(paths)
}

/// The audio path of every row that still has audio.
pub fn audio_paths(db: &Database) -> Result<Vec<String>> {
    let mut statement = db.connection().prepare(
        "SELECT audio_path FROM transcript WHERE audio_path IS NOT NULL ORDER BY created_at",
    )?;
    let paths = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(paths)
}
