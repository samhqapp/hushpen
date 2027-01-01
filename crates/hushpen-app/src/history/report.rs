//! The timing report a person can save or bring to GitHub: how long the last dictations took on
//! what kind of computer. It is built from a list of what may go in, never by taking things out
//! of a row: the words, the names, the times of day and the ids of a row have no way in.
//!
//! The app sends nothing. The person reads the text first, then saves a file or opens a new
//! GitHub issue in the browser with the text in it, and presses submit there.

use super::details::{self, Ends};
use super::{History, save_dialog};
use crate::theme::{self, BODY, StyledType, TOOLBAR_TITLE, radius, space};
use crate::ui::{self, Kind, Notice};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Role, StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_core::catalog;
use hushpen_store::history::{self, Row};
use std::fmt::Write as _;

/// The most dictations in one report.
const MOST: usize = 50;
/// The rows read to find them: imports and reads are not in the report.
const LOOK_AT: usize = 400;
/// The longest address a browser takes from the system. Windows cuts at about 2,000.
const URL_LIMIT: usize = if cfg!(target_os = "windows") {
    2_000
} else {
    7_500
};
const NEW_ISSUE: &str = "https://github.com/samhqapp/hushpen/issues/new";
const ISSUE_TITLE: &str = "Timing report";
const FILE_NAME: &str = "hushpen-timing-report.txt";
/// What stands in for a model that is not in the catalog. Its name is the person's own.
const CUSTOM_MODEL: &str = "custom model";

/// The computer, in words that many computers share.
struct Machine {
    app: String,
    system: String,
    chip: Option<String>,
    memory_gb: Option<u64>,
}

impl Machine {
    fn this() -> Self {
        Self {
            app: hushpen_core::BUILD_VERSION.to_owned(),
            system: hushpen_platform::machine::system(),
            chip: hushpen_platform::machine::chip(),
            memory_gb: hushpen_platform::machine::memory_gb(),
        }
    }
}

/// All that a report takes from one dictation.
#[derive(Default)]
struct Timing {
    clip_s: i64,
    wait_ms: Option<i64>,
    speech_ms: Option<i64>,
    cleanup_ms: Option<i64>,
    network_ms: Option<i64>,
    finish_ms: Option<i64>,
    insert_ms: Option<i64>,
    load_ms: Option<i64>,
    speech_model: Option<String>,
    cleanup_model: Option<String>,
    app: Option<String>,
}

impl Timing {
    fn of(row: &Row) -> Self {
        let ran = row.facts.as_ref();
        let Ends {
            finish_ms,
            insert_ms,
        } = details::ends(row);
        let measured = |ms: Option<i64>| ms.filter(|&ms| ms > 0);
        Self {
            clip_s: (row.duration_ms + 500) / 1000,
            wait_ms: measured(row.process_ms),
            speech_ms: measured(row.transcribe_ms),
            cleanup_ms: measured(row.cleanup_ms),
            network_ms: measured(row.network_ms),
            finish_ms,
            insert_ms,
            load_ms: ran
                .and_then(|ran| ran.load_ms)
                .and_then(|ms| i64::try_from(ms).ok()),
            speech_model: row.model_id.as_deref().map(public_name),
            cleanup_model: ran
                .and_then(|ran| ran.cleanup_model.as_deref())
                .map(public_name),
            app: ran
                .and_then(|ran| ran.app_version.clone())
                .filter(|version| is_version(version)),
        }
    }

    fn line(&self, app: &str, models: &[String]) -> String {
        let mut line = format!("{} s clip:", self.clip_s);
        for (name, ms) in [
            ("wait", self.wait_ms),
            ("speech", self.speech_ms),
            ("cleanup", self.cleanup_ms),
            ("network", self.network_ms),
            ("end", self.finish_ms),
            ("insert", self.insert_ms),
            ("load", self.load_ms),
        ] {
            if let Some(ms) = ms {
                let _ = write!(line, " {name} {ms},");
            }
        }
        let numbers: Vec<String> = [&self.speech_model, &self.cleanup_model]
            .into_iter()
            .flatten()
            .filter_map(|name| models.iter().position(|model| model == name))
            .map(|at| (at + 1).to_string())
            .collect();
        if !numbers.is_empty() {
            let _ = write!(line, " model {},", numbers.join(" and "));
        }
        if let Some(version) = self.app.as_deref().filter(|version| *version != app) {
            let _ = write!(line, " version {version},");
        }
        line.pop();
        line
    }
}

/// The name of a model in the catalog, or the id of one that was in it. Any other model was
/// added by the person.
fn public_name(id: &str) -> String {
    let catalog = catalog::embedded();
    if let Some(entry) = catalog.whisper(id).or_else(|| catalog.llm(id)) {
        return entry.name.clone();
    }
    catalog::RETIRED_SPEECH
        .iter()
        .chain(catalog::RETIRED_LLM)
        .find(|retired| **retired == id)
        .map_or_else(|| CUSTOM_MODEL.to_owned(), |retired| (*retired).to_owned())
}

fn is_version(text: &str) -> bool {
    text.len() <= 16
        && text.starts_with(|ch: char| ch.is_ascii_digit())
        && text.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
}

/// The report of the newest dictations among `rows`, as many as fit in the address of an issue.
fn text(machine: &Machine, rows: &[Row]) -> Option<String> {
    let timings: Vec<Timing> = rows
        .iter()
        .filter(|row| {
            row.kind == "dictation"
                && row.status == "completed"
                && row.duration_ms > 0
                && (row.process_ms.is_some() || row.transcribe_ms.is_some())
        })
        .take(MOST)
        .map(Timing::of)
        .collect();
    (1..=timings.len())
        .rev()
        .map(|count| write_down(machine, &timings[..count]))
        .find(|text| issue_url(text).len() <= URL_LIMIT)
}

fn write_down(machine: &Machine, timings: &[Timing]) -> String {
    let mut models: Vec<String> = Vec::new();
    for name in timings
        .iter()
        .flat_map(|timing| [&timing.speech_model, &timing.cleanup_model])
        .flatten()
    {
        if !models.contains(name) {
            models.push(name.clone());
        }
    }
    let mut text = format!("Hushpen {}\nSystem: {}\n", machine.app, machine.system);
    if let Some(chip) = &machine.chip {
        let _ = writeln!(text, "Chip: {chip}");
    }
    if let Some(gb) = machine.memory_gb {
        let _ = writeln!(text, "Memory: {gb} GB");
    }
    for (index, name) in models.iter().enumerate() {
        let _ = writeln!(text, "Model {}: {name}", index + 1);
    }
    text.push_str("\nLast dictations, times in milliseconds:\n");
    for timing in timings {
        let _ = writeln!(text, "{}", timing.line(&machine.app, &models));
    }
    text
}

/// The page of a new issue with the report filled in. Two line ends keep the lines apart in
/// the Markdown of GitHub.
fn issue_url(text: &str) -> String {
    let encode = |text: &str| {
        let mut out = String::with_capacity(text.len() * 2);
        for byte in text.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(char::from(byte));
                }
                b' ' => out.push('+'),
                _ => {
                    let _ = write!(out, "%{byte:02X}");
                }
            }
        }
        out
    };
    format!(
        "{NEW_ISSUE}?title={}&body={}",
        encode(ISSUE_TITLE),
        encode(text)
    )
}

/// The open sheet: the exact text, and what the last button did.
pub(super) struct Report {
    text: String,
    saved: Option<Result<String, String>>,
}

pub(super) struct ReportFocus {
    pub open: FocusHandle,
    trap: FocusHandle,
    save: FocusHandle,
    issue: FocusHandle,
    close: FocusHandle,
}

impl ReportFocus {
    pub fn new(cx: &mut Context<History>) -> Self {
        let handle = || cx.focus_handle().tab_stop(true);
        Self {
            open: handle(),
            save: handle(),
            issue: handle(),
            close: handle(),
            trap: cx.focus_handle(),
        }
    }
}

impl History {
    /// Shows the timing report before anything is done with it.
    pub fn open_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = history::page(&self.storage.database, "", None, LOOK_AT)
            .map(|page| page.rows)
            .unwrap_or_default();
        match text(&Machine::this(), &rows) {
            Some(text) => {
                self.report = Some(Report { text, saved: None });
                window.focus(&self.report_focus.close, cx);
                hook::record_event("history", "report-open");
            }
            None => {
                self.message = Some("There is no measured dictation to report yet.".to_owned());
            }
        }
        cx.notify();
    }

    pub fn close_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.report.take().is_some() {
            window.focus(&self.report_focus.open, cx);
            cx.notify();
        }
    }

    /// Closes the sheet without moving the focus, for a change of the view.
    pub fn dismiss_report(&mut self) {
        self.report = None;
    }

    #[cfg(test)]
    pub(super) fn report_text(&self) -> Option<&str> {
        self.report.as_ref().map(|report| report.text.as_str())
    }

    fn save_report(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(report) = self.report.as_mut().filter(|_| !self.export_busy) else {
            return;
        };
        report.saved = None;
        let text = report.text.clone();
        let directory = self
            .export_dir
            .clone()
            .unwrap_or_else(super::export::default_directory);
        self.export_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let chosen =
                save_dialog::choose(cx, "Save timing report", directory, FILE_NAME.to_owned())
                    .await;
            let saved = match chosen {
                Ok(None) => None,
                Ok(Some(path)) => Some(match std::fs::write(&path, &text) {
                    Ok(()) => Ok(format!("Saved to {}", path.display())),
                    Err(error) => Err(format!("The file could not be saved: {error}")),
                }),
                Err(message) => Some(Err(message)),
            };
            let _ = this.update(cx, |me, cx| {
                me.export_busy = false;
                if let Some(report) = &mut me.report {
                    report.saved = saved;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_issue(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(report) = &mut self.report else {
            return;
        };
        report.saved = self
            .opener
            .open_url(&issue_url(&report.text))
            .err()
            .map(|error| Err(format!("The browser did not open: {error}")));
        cx.notify();
    }
}

/// The sheet with the exact text of the report, or nothing while it is closed.
pub fn sheet(history: &Entity<History>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let id = |name: &str| hook::id("history", &format!("report.{name}"));
    let (text, saved) = {
        let report = history.read(cx).report.as_ref()?;
        (report.text.clone(), report.saved.clone())
    };
    let arrival = motion::enter(id("arrival"), motion::BASE, window, cx);
    let scroll = ui::scroll_handle(id("place"), window, cx);
    let palette = theme::palette(cx);
    let focus = &history.read(cx).report_focus;
    let act = |act: fn(&mut History, &mut Window, &mut Context<History>)| {
        let history = history.clone();
        move |window: &mut Window, cx: &mut App| {
            history.update(cx, |history, cx| act(history, window, cx));
        }
    };
    let on_key = {
        let close = act(History::close_report);
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key.as_str() == "escape" {
                close(window, cx);
                cx.stop_propagation();
            }
        }
    };
    let header = div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .id(id("title"))
                .test_support()
                .role(Role::Heading)
                .aria_label("Timing report")
                .text_token(TOOLBAR_TITLE)
                .text_color(palette.label)
                .child("Timing report"),
        )
        .child(ui::secondary(palette).whitespace_normal().child(
            "This is all that is in it: no words, no app names, no dates. Nothing is sent until \
             you submit it on GitHub.",
        ));
    let mut body = vec![
        div()
            .id(id("text"))
            .test_support()
            .aria_label(text.clone())
            .p(px(space::MD))
            .rounded(px(radius::GROUP))
            .bg(palette.group)
            .border_1()
            .border_color(palette.separator)
            .text_token(BODY)
            .text_color(palette.label)
            .children(text.lines().map(|line| {
                div()
                    .min_h(px(BODY.size * BODY.line_height))
                    .child(line.to_owned())
            }))
            .into_any_element(),
    ];
    if let Some(saved) = saved {
        let (text, notice) = match saved {
            Ok(text) => (text, Notice::Info),
            Err(text) => (text, Notice::Failure),
        };
        let row = ui::notice_row(palette, id("notice"), text, notice, None);
        body.push(ui::group(id("notices"), palette, vec![row]).into_any_element());
    }
    let button = |name: &str, label, kind, focus: &FocusHandle, press| {
        ui::button(
            palette,
            id(name),
            label,
            kind,
            Some(focus),
            true,
            act(press),
        )
    };
    let footer = div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(space::SM))
        .child(button(
            "close",
            "Close",
            Kind::Plain,
            &focus.close,
            History::close_report,
        ))
        .child(button(
            "save",
            "Save file",
            Kind::Plain,
            &focus.save,
            History::save_report,
        ))
        .child(button(
            "issue",
            "Open GitHub issue",
            Kind::Default,
            &focus.issue,
            History::open_issue,
        ));
    let sheet = ui::Sheet {
        id: id("sheet"),
        scrim: id("scrim"),
        label: "Timing report".into(),
        header: header.into_any_element(),
        body,
        footer: footer.into_any_element(),
        scroll,
    };
    Some(ui::sheet(palette, sheet, &focus.trap, arrival, on_key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_store::history::{Facts, MicKind, Place, ReadPlace};

    const MARK: &str = "ZORVANTA";

    fn machine() -> Machine {
        Machine {
            app: "1.4.2".into(),
            system: "macOS 27".into(),
            chip: Some("Apple M4".into()),
            memory_gb: Some(16),
        }
    }

    /// A dictation with the marker in every column that holds text of the person or the
    /// computer. Every field is written out, so a new column fails to compile here first.
    fn marked() -> Row {
        let mark = || Some(MARK.to_owned());
        Row {
            id: MARK.into(),
            created_at: 1_767_225_600_123,
            kind: "dictation".into(),
            status: "completed".into(),
            error_code: mark(),
            duration_ms: 9_140,
            transcribe_ms: Some(212),
            cleanup_ms: Some(267),
            network_ms: None,
            process_ms: Some(533),
            stages: Some(format!(
                "flushed=41 {MARK}=7 insert_start=481 field={MARK} insert_end=533 {MARK}"
            )),
            model_id: mark(),
            language_requested: mark(),
            language_detected: mark(),
            prompt: mark(),
            raw_text: mark(),
            rule_text: mark(),
            llm_text: mark(),
            llm_outcome: mark(),
            final_text: mark(),
            instruction: mark(),
            insert_outcome: mark(),
            target_app: mark(),
            source_name: mark(),
            audio_path: mark(),
            audio_removed_at: Some(1_767_225_600_456),
            facts: Some(Facts {
                app_version: mark(),
                speech_on: Some(Place::Here),
                cleanup_on: Some(Place::Server),
                cleanup_model: mark(),
                gpu: Some(true),
                in_memory: Some(false),
                load_ms: Some(840),
                microphone: Some(MicKind::Usb),
                read: Some(ReadPlace {
                    name: mark(),
                    voice: mark(),
                    ..ReadPlace::default()
                }),
            }),
        }
    }

    #[test]
    fn nothing_private_of_a_row_comes_out() {
        let text = text(&machine(), &[marked()]).unwrap();
        for out in [text.clone(), issue_url(&text)] {
            assert!(!out.to_uppercase().contains(MARK), "{out}");
            // The date and the time of the dictation, as the row holds them.
            assert!(!out.contains("17672256"), "{out}");
        }
        assert_eq!(
            text,
            "Hushpen 1.4.2\n\
             System: macOS 27\n\
             Chip: Apple M4\n\
             Memory: 16 GB\n\
             Model 1: custom model\n\
             \n\
             Last dictations, times in milliseconds:\n\
             9 s clip: wait 533, speech 212, cleanup 267, end 41, insert 52, load 840, \
             model 1 and 1\n"
        );
    }

    #[test]
    fn only_measured_dictations_are_in_it_and_the_address_stays_short() {
        let row = Row {
            model_id: Some(catalog::SPEECH_DEFAULT.into()),
            facts: Some(Facts {
                app_version: Some("1.4.1".into()),
                ..Facts::default()
            }),
            ..marked()
        };
        let import = Row {
            kind: "import".into(),
            ..row.clone()
        };
        let failed = Row {
            status: "failed".into(),
            ..row.clone()
        };
        assert_eq!(text(&machine(), &[import.clone(), failed.clone()]), None);
        let mut rows = vec![import, failed];
        rows.extend(std::iter::repeat_n(row, 3 * MOST));
        let text = text(&machine(), &rows).unwrap();
        let lines = text.lines().filter(|line| line.contains("clip:")).count();
        assert!((10..=MOST).contains(&lines), "{lines}");
        assert!(issue_url(&text).len() <= URL_LIMIT);
        assert!(text.contains("Model 1: Parakeet v3 Q4\n"));
        assert!(text.contains("version 1.4.1"), "an older version is named");
    }

    #[test]
    fn the_address_of_the_issue_holds_the_whole_text() {
        assert_eq!(
            issue_url("a b:\n1, 2"),
            format!("{NEW_ISSUE}?title=Timing+report&body=a+b%3A%0A1%2C+2")
        );
    }
}
