//! Choosing rows in the History view and writing them to one TXT, SRT, VTT, or JSON file.

use super::{History, save_dialog};
use crate::hook;
use gpui_kit::{AsyncApp, Context};
use hushpen_core::export::{self, Format, Item};
use hushpen_store::db::Database;
use hushpen_store::history::{self, Row};
use hushpen_store::meeting;
use serde_json::{Value, json};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The file that the last export wrote.
#[derive(Debug, Clone)]
pub struct Exported {
    pub path: PathBuf,
    pub format: Format,
    pub rows: usize,
    pub bytes: usize,
}

impl Exported {
    /// What the view says once the file is written.
    pub fn notice(&self) -> String {
        let noun = if self.rows == 1 {
            "transcript"
        } else {
            "transcripts"
        };
        format!(
            "Exported {} {noun} to {}.",
            self.rows,
            shown_path(&self.path)
        )
    }

    pub fn json(&self) -> Value {
        json!({
            "path": self.path.display().to_string(),
            "format": self.format.extension(),
            "rows": self.rows,
            "bytes": self.bytes,
        })
    }
}

impl History {
    pub fn selecting(&self) -> bool {
        self.selecting
    }

    pub fn selection(&self) -> &[String] {
        &self.selection
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selection.iter().any(|selected| selected == id)
    }

    pub fn export_menu_open(&self) -> bool {
        self.export_menu
    }

    pub fn exporting(&self) -> bool {
        self.export_busy
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn last_export(&self) -> Option<&Exported> {
        self.last_export.as_ref()
    }

    /// Turns the selecting mode on or off. Leaving it forgets the selection.
    pub fn set_selecting(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.selecting == on {
            return;
        }
        self.selecting = on;
        if !on {
            self.selection.clear();
        }
        self.export_menu = false;
        self.message = None;
        hook::record_event("history", if on { "select-on" } else { "select-off" });
        cx.notify();
    }

    /// Adds the row to the selection, or takes it out when it is in.
    pub fn toggle_selected(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selecting = true;
        match self.selection.iter().position(|selected| selected == id) {
            Some(at) => {
                self.selection.remove(at);
            }
            None => self.selection.push(id.to_owned()),
        }
        self.message = None;
        hook::record_event("history", &format!("selected {}", self.selection.len()));
        cx.notify();
    }

    /// Makes `ids` the whole selection.
    pub fn select_only(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        self.selecting = true;
        self.selection.clear();
        for id in ids {
            if !self.selection.contains(&id) {
                self.selection.push(id);
            }
        }
        self.message = None;
        hook::record_event("history", &format!("selected {}", self.selection.len()));
        cx.notify();
    }

    /// Selects every row that is loaded, or none when all of them are already selected.
    pub fn toggle_select_all(&mut self, cx: &mut Context<Self>) {
        let loaded: Vec<String> = self.rows.iter().map(|row| row.id.clone()).collect();
        let all = !loaded.is_empty() && loaded.iter().all(|id| self.is_selected(id));
        self.select_only(if all { Vec::new() } else { loaded }, cx);
    }

    pub fn toggle_export_menu(&mut self, cx: &mut Context<Self>) {
        self.export_menu = !self.export_menu;
        self.picked = true;
        self.message = None;
        cx.notify();
    }

    /// Takes a row that is gone from the selection.
    pub(super) fn forget_selected(&mut self, id: &str) {
        self.selection.retain(|selected| selected != id);
    }

    /// Writes the chosen rows to one file in `format`. The rows are `ids`, or the selection,
    /// or the open transcript, in that order. The save dialog asks for the path; the file is
    /// written when it answers, and the state shows the result.
    pub fn export(
        &mut self,
        format: Format,
        ids: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.export_busy {
            return self.refuse("A save dialog is already open.".into(), cx);
        }
        let ids = match ids.filter(|ids| !ids.is_empty()) {
            Some(ids) => ids,
            None if !self.selection.is_empty() => self.selection.clone(),
            None => match &self.detail {
                Some(open) => vec![open.id.clone()],
                None => return self.refuse("Select transcripts to export first.".into(), cx),
            },
        };
        let file = match ExportFile::of(&self.storage.database, format, &ids) {
            Ok(file) => file,
            Err(message) => return self.refuse(message, cx),
        };
        let directory = self.export_dir.clone().unwrap_or_else(default_directory);
        self.export_busy = true;
        self.message = None;
        self.notice = None;
        hook::record_event("history", &format!("export-dialog {}", format.extension()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let saved = file.save(cx, directory).await;
            let _ = this.update(cx, |me, cx| {
                me.export_busy = false;
                me.finish_export(saved, cx);
            });
        })
        .detach();
        Ok(())
    }

    fn finish_export(&mut self, saved: Result<Option<Exported>, String>, cx: &mut Context<Self>) {
        match saved {
            Ok(None) => hook::record_event("history", "export-cancelled"),
            Err(message) => {
                self.message = Some(message);
                hook::record_event("history", "export-failed");
            }
            Ok(Some(exported)) => {
                self.export_dir = exported.path.parent().map(Path::to_path_buf);
                self.notice = Some(exported.notice());
                hook::record_event(
                    "history",
                    &format!("export-written {}", exported.path.display()),
                );
                self.last_export = Some(exported);
                self.export_menu = false;
            }
        }
        cx.notify();
    }
}

/// The text of one export file and the name the save dialog suggests for it. History and the
/// Manual queue both write their exports through it.
pub(crate) struct ExportFile {
    format: Format,
    content: String,
    name: String,
    rows: usize,
}

impl ExportFile {
    /// The rows `ids` in `format`. A row that is gone is left out; with none left, or with no
    /// words in a text format, there is nothing to export.
    pub(crate) fn of(database: &Database, format: Format, ids: &[String]) -> Result<Self, String> {
        let items = items(database, ids)?;
        if format != Format::Json && !export::has_text(&items) {
            let message = match items.len() {
                1 => "This transcript has no text to export.",
                _ => "None of the selected transcripts has text to export.",
            };
            return Err(message.into());
        }
        Ok(Self {
            format,
            content: export::render(format, &items),
            name: suggested_name(format, &items),
            rows: items.len(),
        })
    }

    /// Asks where to save the file, then writes it there. `Ok(None)` is a cancelled dialog.
    pub(crate) async fn save(
        self,
        cx: &mut AsyncApp,
        directory: PathBuf,
    ) -> Result<Option<Exported>, String> {
        let Some(path) =
            save_dialog::choose(cx, "Export transcripts", directory, self.name).await?
        else {
            return Ok(None);
        };
        let path = write_export(path, self.format.extension(), &self.content)?;
        Ok(Some(Exported {
            path,
            format: self.format,
            rows: self.rows,
            bytes: self.content.len(),
        }))
    }
}

fn items(database: &Database, ids: &[String]) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    for id in ids {
        let Some(row) = history::get(database, id).map_err(|error| error.to_string())? else {
            if let Some(item) = meeting_item(database, id).map_err(|error| error.to_string())? {
                items.push(item);
            }
            continue;
        };
        let segments = history::segments(database, id).map_err(|error| error.to_string())?;
        items.push(item_of(&row, &segments));
    }
    if items.is_empty() {
        return Err("Those transcripts are no longer in the history.".to_owned());
    }
    Ok(items)
}

/// A meeting shares the History export path without duplicating its transcript
/// in the dictation table. Resolve speaker names at export time.
pub(super) fn meeting_item(db: &Database, id: &str) -> hushpen_store::Result<Option<Item>> {
    let Some(meeting) = meeting::get(db, id)?.filter(|m| m.state == meeting::State::Ready) else {
        return Ok(None);
    };
    let notes = crate::meetings::notes_for(
        &meeting,
        meeting::turns(db, id)?,
        &meeting::speakers(db, id)?,
    );
    let text = notes.render(hushpen_core::meeting::notes::Format::Plain);
    Ok(Some(Item {
        id: meeting.id,
        created_at_ms: meeting.started_at,
        kind: "meeting".into(),
        status: "completed".into(),
        duration_ms: notes.duration_ms,
        final_text: (!notes.turns.is_empty()).then_some(text),
        segments: notes
            .turns
            .into_iter()
            .map(|turn| export::Segment {
                start_ms: turn.start_ms,
                end_ms: turn.end_ms,
                text: format!("{}: {}", turn.speaker, turn.text),
            })
            .collect(),
        ..Item::default()
    }))
}

fn item_of(row: &Row, segments: &[history::Segment]) -> Item {
    Item {
        id: row.id.clone(),
        created_at_ms: row.created_at,
        kind: row.kind.clone(),
        status: row.status.clone(),
        error_code: row.error_code.clone(),
        duration_ms: row.duration_ms,
        model_id: row.model_id.clone(),
        language_requested: row.language_requested.clone(),
        language_detected: row.language_detected.clone(),
        target_app: row.target_app.clone(),
        raw_text: row.raw_text.clone(),
        final_text: row.final_text.clone(),
        segments: segments
            .iter()
            .map(|segment| export::Segment {
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                text: segment.text.clone(),
            })
            .collect(),
    }
}

/// `hushpen-2026-10-08-1405.srt` for one transcript, `hushpen-3-transcripts.srt` for more.
fn suggested_name(format: Format, items: &[Item]) -> String {
    let stem = match items {
        [only] => {
            let iso = export::iso_utc(only.created_at_ms);
            format!("hushpen-{}-{}{}", &iso[..10], &iso[11..13], &iso[14..16])
        }
        many => format!("hushpen-{}-transcripts", many.len()),
    };
    format!("{stem}.{}", format.extension())
}

pub(crate) fn write_export(
    mut path: PathBuf,
    extension: &str,
    content: &str,
) -> Result<PathBuf, String> {
    let inferred = path.extension().is_none();
    if inferred {
        path.set_extension(extension);
    }
    // Finish writing before replacing a previous export. The dialog could only
    // have confirmed replacement of the exact name the user chose.
    let save = || -> io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        file.write_all(content.as_bytes())?;
        if inferred {
            file.persist_noclobber(&path)?;
        } else {
            file.persist(&path)?;
        }
        Ok(())
    };
    save().map_err(|error| {
        log::warn!("the export file was not written: {error}");
        if inferred && error.kind() == io::ErrorKind::AlreadyExists {
            return format!(
                "{} already exists. Choose another name or select the file to replace it.",
                shown_path(&path)
            );
        }
        format!(
            "The file could not be written to {}: {error}",
            shown_path(&path)
        )
    })?;
    Ok(path)
}

pub(crate) fn default_directory() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// `~/...` for a path under the home folder.
pub(crate) fn shown_path(path: &Path) -> String {
    std::env::home_dir()
        .and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf))
        .map_or_else(
            || path.display().to_string(),
            |rest| format!("~/{}", rest.display()),
        )
}

#[test]
fn only_the_name_chosen_in_the_dialog_can_replace_an_export() {
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let name = dir.path().join("会議");
    let target = name.with_extension("txt");
    assert_eq!(write_export(name.clone(), "txt", "first").unwrap(), target);
    assert!(write_export(name, "txt", "second").is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "first");
    write_export(target.clone(), "txt", "third").unwrap();
    assert_eq!(fs::read_to_string(target).unwrap(), "third");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
