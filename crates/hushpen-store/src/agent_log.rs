//! Local request metadata only. This database is outside transcript sync and
//! the main database's migration backups. It never receives a body or a URL.
use rusqlite::{Connection, params};
use std::path::Path;

const WEEK: u64 = 7 * 24 * 60 * 60 * 1000;
const CAP: usize = 4096;
const FILE: &str = "agent_requests.db";
#[derive(Clone, Debug)]
pub struct Recent {
    pub agent: String,
    pub part: &'static str,
    pub unix_ms: u64,
    pub ms: u64,
    pub code: u16,
    pub done: bool,
}

fn open(dir: &Path) -> rusqlite::Result<Connection> {
    let file = dir.join(FILE);
    let db = Connection::open(file)?;
    db.execute_batch(
        "PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS requests (
        agent TEXT NOT NULL, part TEXT NOT NULL, time INTEGER NOT NULL,
        elapsed INTEGER NOT NULL, code INTEGER NOT NULL);",
    )?;
    Ok(db)
}

fn prune(db: &Connection, now: u64) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM requests WHERE time < ?1 OR rowid <=
         (SELECT rowid FROM requests ORDER BY rowid DESC LIMIT 1 OFFSET ?2)",
        params![now.saturating_sub(WEEK) as i64, CAP as i64],
    )?;
    Ok(())
}

pub fn expire(dir: &Path, now: u64) -> rusqlite::Result<()> {
    if dir.join(FILE).is_file() {
        prune(&open(dir)?, now)?;
    }
    Ok(())
}

pub fn record(dir: &Path, row: &Recent) -> rusqlite::Result<()> {
    let mut db = open(dir)?;
    let tx = db.transaction()?;
    tx.execute(
        "INSERT INTO requests VALUES (?1,?2,?3,?4,?5)",
        params![
            row.agent,
            row.part,
            row.unix_ms as i64,
            row.ms as i64,
            row.code
        ],
    )?;
    prune(&tx, row.unix_ms)?;
    tx.commit()
}

pub fn page(dir: &Path, now: u64, offset: usize, limit: usize) -> rusqlite::Result<Vec<Recent>> {
    if !dir.join(FILE).is_file() || offset >= CAP {
        return Ok(vec![]);
    }
    let db = open(dir)?;
    let mut stmt=db.prepare("SELECT agent, part, time, elapsed, code FROM requests WHERE time >= ?1 ORDER BY rowid DESC LIMIT ?2 OFFSET ?3")?;
    stmt.query_map(
        params![
            now.saturating_sub(WEEK) as i64,
            limit.min(100) as i64,
            offset as i64
        ],
        |r| {
            let part: String = r.get(1)?;
            let code: u16 = r.get(4)?;
            Ok(Recent {
                agent: r.get(0)?,
                part: [
                    "transcribe",
                    "speak",
                    "clean",
                    "ask",
                    "history",
                    "health",
                    "models",
                ]
                .into_iter()
                .find(|p| *p == part)
                .unwrap_or("unknown"),
                unix_ms: r.get::<_, i64>(2)?.max(0) as u64,
                ms: r.get::<_, i64>(3)?.max(0) as u64,
                code,
                done: code == 200,
            })
        },
    )?
    .collect()
}

pub fn clear(dir: &Path) -> rusqlite::Result<()> {
    if dir.join(FILE).is_file() {
        open(dir)?.execute("DELETE FROM requests", [])?;
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn agents_metadata_survives_restart_expires_and_clears_with_history() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let history = crate::db::Database::open(&dir.join("history.db")).unwrap();
    let path = dir.join("history.db");
    assert_eq!(
        crate::history::agent_results(&path, None).unwrap()["count"],
        0
    );
    assert_eq!(
        crate::history::agent_results(&path, Some("hello")).unwrap()["data"],
        serde_json::json!([])
    );
    let row = Recent {
        agent: "test".into(),
        part: "clean",
        unix_ms: 100,
        ms: 8,
        code: 403,
        done: false,
    };
    record(dir, &row).unwrap();
    let saved = page(dir, 101, 0, 1).unwrap();
    assert_eq!(saved[0].code, 403);
    assert!(!saved[0].done);
    expire(dir, WEEK + 101).unwrap();
    assert!(page(dir, 100, 0, 1).unwrap().is_empty());
    open(dir)
        .unwrap()
        .execute_batch(
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<4100)
        INSERT INTO requests SELECT 'test','health',100,i,200 FROM n;",
        )
        .unwrap();
    record(dir, &row).unwrap();
    assert_eq!(page(dir, 100, 1, 1000).unwrap().len(), 100);
    assert_eq!(page(dir, 100, 1, 1).unwrap()[0].ms, 4100);
    assert_eq!(page(dir, 100, CAP - 1, 10).unwrap().len(), 1);
    crate::history::clear(&history).unwrap();
    assert!(page(dir, 100, 0, 1).unwrap().is_empty());
}
