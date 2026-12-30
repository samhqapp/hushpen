//! Engine: the GPU (on macOS, where the engine has Metal) and the thread count of the speech
//! engine.

use super::Page;
use crate::settings::{Settings, slots};
use gpui_kit::{AnyElement, App};
use hushpen_core::idle::Policy;
use hushpen_core::os::Os;

/// The thread counts offered besides Automatic, up to the CPUs of this computer.
const THREAD_CHOICES: [i64; 7] = [1, 2, 4, 6, 8, 12, 16];

/// The choices of this system with the line under the row for each. Keep in memory is the
/// Load before you speak switch now (D-59), so the menu offers only the rules that unload.
const IDLE_CHOICES: &[(Policy, &str, &str)] = &[
    (
        Policy::PageOut,
        "Move to disk",
        "After the idle time, moves the model to disk. The next dictation brings it back.",
    ),
    (
        Policy::Unload,
        "Unload",
        "Frees the memory after the idle time. The next use loads it again.",
    ),
];

fn stored_policy(page: &Page, cx: &App) -> Policy {
    let stored = page.settings.read(cx).stored_str("engine.idlePolicy");
    Policy::parse(Some(&stored), Os::current().capabilities(false, false))
}

/// The speech model of this computer, with the memory it takes once loaded.
fn speech_model(page: &Page, cx: &App) -> (String, Option<String>) {
    let stored = page.settings.read(cx).stored_str("dictation.modelId");
    let language = page.settings.read(cx).stored_str("dictation.language");
    hushpen_engine::speech_choice(&stored, &language).map_or_else(
        || ("The speech model".to_owned(), None),
        |entry| {
            let name = entry.name.as_str();
            let name = name.split_once(" by ").map_or(name, |(model, _)| model);
            (name.to_owned(), idle_memory(entry))
        },
    )
}

fn idle_memory(entry: &hushpen_core::catalog::ModelEntry) -> Option<String> {
    let bytes = entry.info.as_ref()?.ram_idle_bytes;
    (bytes > 0).then(|| crate::models::panel::format_size(bytes))
}

#[test]
fn loaded_model_uses_resident_memory_instead_of_download_size() {
    let mut entry = hushpen_engine::speech_choice("tinyasr-en", "en")
        .unwrap()
        .clone();
    entry.info.as_mut().unwrap().ram_idle_bytes = 320_000_000;
    assert_eq!(idle_memory(&entry).as_deref(), Some("320 MB"));
    entry.info = None;
    assert_eq!(idle_memory(&entry), None);
}

/// Load before you speak (D-59): on keeps the speech model loaded at all times, so dictation
/// starts at once. It is the old Keep in memory choice of When idle, so it reads and writes
/// `engine.idlePolicy` and the stored choice carries over.
pub fn load_before_speak(page: &Page, cx: &mut App) -> AnyElement {
    let on = stored_policy(page, cx) == Policy::Keep;
    let (name, size) = speech_model(page, cx);
    let mut detail = if on {
        format!("{name} stays loaded, so dictation starts at once.")
    } else {
        format!("Keeps {name} loaded so dictation starts at once.")
    };
    if let Some(size) = size {
        detail.push_str(&format!(" Uses about {size} of RAM while idle."));
    }
    page.toggle(
        "engine.loadBeforeSpeak",
        "Keep the speech model loaded",
        &detail,
        on,
        slots::LOAD_BEFORE_SPEAK,
        Settings::toggle_load_before_speak,
    )
}

/// While Load before you speak is on, When idle and Idle time read what it does, dimmed.
fn kept(
    page: &Page,
    name: &'static str,
    title: &'static str,
    detail: &str,
    current: String,
    slot: usize,
) -> AnyElement {
    crate::ui::menu_row(
        page.palette,
        detail,
        crate::ui::PopUp {
            id: super::settings_id(name),
            label: title,
            current,
            enabled: false,
            focus: &page.focus[slot],
            menu: None,
        },
        |_| {},
    )
}

pub fn idle_policy(page: &Page, cx: &mut App) -> AnyElement {
    let policy = stored_policy(page, cx);
    if policy == Policy::Keep {
        return kept(
            page,
            "engine.idlePolicy",
            "When the model is not used",
            "Stays loaded while \u{201c}Keep the speech model loaded\u{201d} is on",
            "Keep in memory".to_owned(),
            slots::IDLE_POLICY,
        );
    }
    let (_, label, detail) = IDLE_CHOICES
        .iter()
        .find(|(choice, ..)| *choice == policy)
        .copied()
        .unwrap_or(IDLE_CHOICES[0]);
    if !Os::current().capabilities(false, false).page_out {
        return crate::ui::one_choice_row(
            page.palette,
            super::settings_id("engine.idlePolicy"),
            "When the model is not used",
            detail,
            label,
        );
    }
    let menu = page.picker_open("engine.idlePolicy", cx).then(|| {
        page.options(
            "engine.idlePolicy",
            IDLE_CHOICES
                .iter()
                .map(|(choice, label, _)| {
                    (
                        choice.as_str().to_owned(),
                        (*label).to_owned(),
                        *choice == policy,
                    )
                })
                .collect(),
            &page.options,
            Settings::set_idle_policy,
        )
    });
    page.menu(
        "engine.idlePolicy",
        "When the model is not used",
        detail,
        label.to_owned(),
        slots::IDLE_POLICY,
        menu,
    )
}

/// The idle time counts only for Page out and Unload, so it is dim while the model stays loaded.
pub fn idle_minutes(page: &Page, cx: &mut App) -> Vec<AnyElement> {
    let stored = page
        .settings
        .read(cx)
        .stored_f64("engine.idleMinutes")
        .unwrap_or(15.0) as i64;
    let detail = "Counted from the end of the last dictation or read-aloud.";
    if stored_policy(page, cx) == Policy::Keep {
        return vec![kept(
            page,
            "engine.idleMinutes",
            "Idle time",
            detail,
            format!("{stored} minutes"),
            slots::IDLE_MINUTES,
        )];
    }
    let menu = page.picker_open("engine.idleMinutes", cx).then(|| {
        let mut values = vec![5, 15, 30, 60, stored];
        values.sort_unstable();
        values.dedup();
        page.options(
            "engine.idleMinutes",
            values
                .into_iter()
                .map(|minutes| {
                    (
                        minutes.to_string(),
                        format!("{minutes} minutes"),
                        minutes == stored,
                    )
                })
                .collect(),
            &page.options,
            |me, value, cx| {
                if let Ok(minutes) = value.parse() {
                    me.set_idle_minutes(minutes, cx);
                }
            },
        )
    });
    vec![page.menu(
        "engine.idleMinutes",
        "Idle time",
        detail,
        format!("{stored} minutes"),
        slots::IDLE_MINUTES,
        menu,
    )]
}

pub fn gpu(page: &Page, cx: &mut App) -> AnyElement {
    let on = page.settings.read(cx).stored_bool("engine.useGpu");
    page.toggle(
        "engine.gpu",
        "Use the GPU",
        "The graphics chip runs the speech and AI models faster.",
        on,
        slots::GPU,
        Settings::toggle_gpu,
    )
}

pub fn threads(page: &Page, cx: &mut App) -> AnyElement {
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    // `auto` is text, so only a stored count reads as a number.
    let stored = page
        .settings
        .read(cx)
        .stored_f64("engine.threads")
        .map(|count| count as i64);
    let range = hushpen_store::settings::range("engine.threads");
    let mut counts: Vec<i64> = THREAD_CHOICES
        .into_iter()
        .filter(|count| usize::try_from(*count).is_ok_and(|count| count <= cpus))
        .chain(stored)
        .filter(|count| {
            range
                .as_ref()
                .is_some_and(|range| range.contains(&(*count as f64)))
        })
        .collect();
    counts.sort_unstable();
    counts.dedup();
    let automatic = format!("Automatic ({})", hushpen_core::threads::auto_threads(cpus));
    let current = stored.map_or_else(|| automatic.clone(), threads_label);
    let menu = page.picker_open("engine.threads", cx).then(|| {
        let choices = std::iter::once(("auto".to_owned(), automatic, stored.is_none()))
            .chain(counts.into_iter().map(|count| {
                (
                    count.to_string(),
                    threads_label(count),
                    Some(count) == stored,
                )
            }))
            .collect();
        page.options("engine.threads", choices, &page.options, |me, value, cx| {
            me.set_threads(value.parse().ok(), cx)
        })
    });
    page.menu(
        "engine.threads",
        "Threads",
        "The CPU threads the speech engine uses.",
        current,
        slots::THREADS,
        menu,
    )
}

fn threads_label(count: i64) -> String {
    match count {
        1 => "1 thread".to_owned(),
        count => format!("{count} threads"),
    }
}
