use super::*;
use crate::controller::testkit::{Rig, rig};
use crate::import::{Import, Parts as ImportParts};
use crate::read_aloud::{Parts as ReadParts, ReadAloud};
use crate::settings::search::RowId;
use crate::settings::{Parts as SettingsParts, Settings, SettingsPage, reading_rows};
use crate::shortcuts::Shortcuts;
use crate::storage::Storage;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
use hushpen_core::shortcut::{Platform, Slot};
use hushpen_speech::{Pcm, SpeechEngine, SpeechError, Voice};
use serde_json::Value;
use std::rc::Rc;
use std::sync::Arc;

struct Mute;

impl SpeechEngine for Mute {
    fn voices(&self) -> Result<Vec<Voice>, SpeechError> {
        Ok(Vec::new())
    }

    fn speak(&self, _: &str, _: Option<&str>, _: f32) -> Result<Pcm, SpeechError> {
        Err(SpeechError::failed("mute"))
    }
}

struct Fixture {
    files: Entity<Files>,
    import: Entity<Import>,
    read: Entity<ReadAloud>,
    storage: Rc<Storage>,
    folder: tempfile::TempDir,
    /// Holds the data folder.
    _rig: Rig,
}

fn open(cx: &mut TestAppContext) -> (Fixture, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let rig = rig(cx, &["base"], "base");
    let storage = Rc::clone(&rig.storage);
    let idle: crate::models::Spawner = Rc::new(|_| Ok(()));
    let import = cx.new(|cx| {
        Import::new(
            ImportParts {
                storage: Rc::clone(&storage),
                models: rig.models.clone(),
                controller: rig.controller.clone(),
                run: Arc::new(|_, _, _| unreachable!("no job runs")),
                spawn: Rc::clone(&idle),
                clock: Rc::new(|| 0),
            },
            cx,
        )
    });
    let window = cx.add_empty_window();
    let read = window.update(|window, cx| {
        cx.new(|cx| {
            ReadAloud::new(
                ReadParts {
                    storage: Rc::clone(&storage),
                    kokoro: Arc::new(Mute),
                    phonon: Arc::new(Mute),
                    neutts: Arc::new(Mute),
                    spawn: idle,
                    silent: true,
                },
                window,
                cx,
            )
        })
    });
    let files =
        window.update(|_, cx| cx.new(|cx| Files::new(import.clone(), Some(read.clone()), cx)));
    let fixture = Fixture {
        files,
        import,
        read,
        storage,
        folder: tempfile::tempdir().unwrap(),
        _rig: rig,
    };
    (fixture, window)
}

fn file(fixture: &Fixture, name: &str, body: &str) -> PathBuf {
    let path = fixture.folder.path().join(name);
    std::fs::write(&path, body).unwrap();
    path
}

/// Drops `paths` and returns the view that takes them, the files in the queue, and the letters in
/// Talk back.
fn drop_on(
    cx: &mut VisualTestContext,
    fixture: &Fixture,
    paths: Vec<PathBuf>,
) -> (View, usize, Value) {
    let view = fixture.files.update(cx, |files, cx| {
        let view = files.view_of(&paths);
        files.drop_paths(paths, cx);
        view
    });
    let queued = fixture
        .import
        .read_with(cx, |import, _| import.items().len());
    let chars = cx.update(|_, cx| fixture.read.read(cx).state_json(cx))["text_chars"].clone();
    (view, queued, chars)
}

#[gpui_kit::test]
fn dropped_audio_and_video_go_in_the_queue(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let paths = vec![
        file(&fixture, "talk.mp3", "audio"),
        file(&fixture, "film.mkv", "video"),
    ];
    assert_eq!(
        drop_on(cx, &fixture, paths),
        (View::Manual, 2, Value::from(0))
    );
}

#[gpui_kit::test]
fn dropped_text_files_open_in_talk_back_in_their_order(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let paths = vec![
        file(&fixture, "one.TXT", "Some words."),
        file(&fixture, "two.md", "More words."),
    ];
    // Both texts with an empty line between them.
    assert_eq!(
        drop_on(cx, &fixture, paths),
        (View::TalkBack, 0, Value::from(24))
    );
}

#[gpui_kit::test]
fn a_mixed_drop_fills_talk_back_and_the_queue(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let paths = vec![
        file(&fixture, "notes.md", "words"),
        file(&fixture, "talk.wav", "audio"),
    ];
    assert_eq!(
        drop_on(cx, &fixture, paths),
        (View::Manual, 1, Value::from(5))
    );
}

fn frame(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle) {
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

/// Talk back in a window of the app's size.
fn read_aloud_window(cx: &mut TestAppContext) -> (Fixture, gpui_kit::AnyWindowHandle) {
    let (fixture, handle, _) = read_aloud_shell(cx);
    (fixture, handle)
}

/// The same, with the shell of the window.
fn read_aloud_shell(
    cx: &mut TestAppContext,
) -> (
    Fixture,
    gpui_kit::AnyWindowHandle,
    Entity<crate::shell::Shell>,
) {
    use crate::shell::Shell;
    use crate::theme::space;
    use gpui_kit::{Bounds, Point, WindowBounds, WindowOptions, px, size};

    let (fixture, _) = open(cx);
    let (handle, shell) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
                })),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Shell::new(window, cx)),
        )
        .expect("open test window")
    });
    shell.update(cx, |shell, cx| {
        shell.attach_files(fixture.files.clone(), cx);
        shell.select(View::TalkBack, cx);
    });
    frame(cx, handle);
    (fixture, handle, shell)
}

#[gpui_kit::test]
fn the_home_tabs_sit_at_the_right_end_of_the_title_bar(cx: &mut TestAppContext) {
    let (_fixture, handle, shell) = read_aloud_shell(cx);
    shell.update(cx, |shell, cx| shell.select(View::Manual, cx));
    frame(cx, handle);
    let (control, pane, title, page) = cx
        .update_window(handle, |_, window, _| {
            (
                window.find("files.mode").bounds(),
                window.find("toolbar.drag").bounds(),
                window.find("view.title").bounds(),
                window.find("files.view").bounds(),
            )
        })
        .unwrap();
    let gap = f32::from(pane.right()) - f32::from(control.right());
    assert!(
        (gap - crate::theme::space::PAGE_MARGIN).abs() < 0.5,
        "the pane margin at the right: {gap}"
    );
    let center_y = f32::from(control.origin.y) + f32::from(control.size.height) / 2.0;
    assert!(
        (center_y - crate::theme::size::CHROME_CENTER).abs() < 0.5,
        "on the chrome line: {center_y}"
    );
    assert!(control.left() > title.right(), "right of the view title");
    assert!(
        page.top() >= control.bottom(),
        "the page starts under the title bar band"
    );
}

#[gpui_kit::test]
fn left_and_right_in_the_title_bar_control_switch_the_tab(cx: &mut TestAppContext) {
    let (_fixture, handle, shell) = read_aloud_shell(cx);
    shell.update(cx, |shell, cx| shell.select(View::Manual, cx));
    frame(cx, handle);
    // The chosen Transcribe tab: a click in the middle would pick Home.
    cx.update_window(handle, |_, window, cx| {
        window.click("files.mode.transcribe", cx)
    })
    .unwrap();
    for (key, expected) in [("left", View::Home), ("right", View::Manual)] {
        cx.update_window(handle, |_, window, cx| window.press(key, cx))
            .unwrap();
        frame(cx, handle);
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.active()),
            expected,
            "{key}"
        );
    }
}

/// Settings with the shortcuts, in the window of `shell`.
fn with_settings(
    cx: &mut TestAppContext,
    fixture: &Fixture,
    shell: &Entity<crate::shell::Shell>,
) -> (Entity<Settings>, Entity<Shortcuts>) {
    let storage = Rc::clone(&fixture.storage);
    let keys = cx.new(|cx| Shortcuts::new(Rc::clone(&storage), Platform::Linux, cx));
    let parts = SettingsParts {
        storage,
        mic: fixture._rig.mic.clone(),
        login: None,
        default_data_dir: None,
        restart: None,
    };
    let settings = cx.new(|cx| Settings::new(parts, cx));
    settings.update(cx, |settings, cx| {
        settings.attach_read_aloud(fixture.read.clone(), cx)
    });
    shell.update(cx, |shell, cx| {
        shell.attach_shortcuts(keys.clone(), cx);
        shell.attach_settings(settings.clone(), cx);
    });
    (settings, keys)
}

/// A setting of reading aloud shows on Talk back and in Settings. A new one that only one place
/// draws fails here.
#[gpui_kit::test]
fn every_reading_setting_shows_on_talk_back_and_in_settings(cx: &mut TestAppContext) {
    let (fixture, handle, shell) = read_aloud_shell(cx);
    let _settings = with_settings(cx, &fixture, &shell);
    fixture.read.update(cx, |read, cx| read.toggle_advanced(cx));
    fixture
        .storage
        .toggle_advanced(SettingsPage::ReadAloud.key());
    // The element of each setting in Settings, and the one on Talk back where it looks different.
    let places = |row: RowId| match row {
        RowId::Voice => ("settings.readAloud.model", "read.voices"),
        RowId::ReadSpeed => ("settings.readAloud.speed", "read.speed"),
        // Each voice on Talk back has a button that plays it.
        RowId::ReadPreview => ("settings.readAloud.preview", "read.voice.listen.0"),
        RowId::Blend => ("settings.readAloud.add", "settings.readAloud.add"),
        RowId::ReadAloud => ("settings.shortcut.readAloud", "settings.shortcut.readAloud"),
        new => panic!("say here how {new:?} looks in Settings and on Talk back"),
    };
    let rows: Vec<RowId> = reading_rows().collect();
    assert!(rows.len() >= 5, "{rows:?}");
    for in_settings in [true, false] {
        shell.update(cx, |shell, cx| {
            if in_settings {
                shell.open_settings(SettingsPage::ReadAloud, cx);
            } else {
                shell.select(View::TalkBack, cx);
            }
        });
        frame(cx, handle);
        frame(cx, handle);
        for row in &rows {
            let (there, here) = places(*row);
            let id = if in_settings { there } else { here };
            let shown = cx
                .update_window(handle, |_, window, _| window.try_find(id).is_some())
                .unwrap();
            assert!(shown, "{row:?} is missing, in Settings: {in_settings}");
        }
    }
    // Talk back has a row to hear the voices only while they are mixed.
    for mixed in [false, true] {
        if mixed {
            let added = fixture.read.update(cx, |read, cx| read.add_blend_voice(cx));
            added.unwrap();
            frame(cx, handle);
        }
        let shown = cx
            .update_window(handle, |_, window, _| {
                let row = window.try_find("settings.readAloud.preview.row");
                row.is_some()
            })
            .unwrap();
        assert_eq!(shown, mixed);
    }
}

#[gpui_kit::test]
fn the_hint_names_the_key_that_is_set_and_opens_its_setting(cx: &mut TestAppContext) {
    let (fixture, handle, shell) = read_aloud_shell(cx);
    let (settings, keys) = with_settings(cx, &fixture, &shell);
    let hint = |cx: &mut TestAppContext| {
        frame(cx, handle);
        cx.update_window(handle, |_, window, _| {
            let hint = window.try_find("read.hint");
            hint.and_then(|hint| hint.label().map(str::to_owned))
        })
        .unwrap()
    };
    assert_eq!(hint(cx), None, "the empty page says it in the middle");
    fixture.read.update(cx, |read, cx| {
        read.set_text("Hello there.", TextFormat::Plain, cx)
    });
    let first = keys.read_with(cx, |keys, _| keys.display(Slot::ReadAloud));
    assert_eq!(
        hint(cx),
        Some(format!("Select text anywhere, press {first}"))
    );
    keys.update(cx, |keys, cx| keys.set_on(Slot::ReadAloud, false, cx))
        .unwrap();
    assert_eq!(hint(cx).as_deref(), Some("Set a key to read selected text"));
    cx.update_window(handle, |_, window, cx| window.click("read.hint", cx))
        .unwrap();
    frame(cx, handle);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active()),
        View::Settings
    );
    assert_eq!(
        settings.read_with(cx, |settings, _| settings.page),
        SettingsPage::ReadAloud
    );
}

#[gpui_kit::test]
fn a_click_goes_on_with_an_earlier_text_and_pastes_another(cx: &mut TestAppContext) {
    use hushpen_store::history::{self, Row};

    let (fixture, handle, shell) = read_aloud_shell(cx);
    let row = Row {
        id: "E".to_owned(),
        created_at: 1_000,
        kind: "read".to_owned(),
        status: "completed".to_owned(),
        duration_ms: 60_000,
        final_text: Some("An earlier text.".to_owned()),
        source_name: Some("Heart".to_owned()),
        ..Row::default()
    };
    history::save(&fixture.storage.database, &row, &[]).unwrap();
    shell.update(cx, |shell, cx| shell.select(View::Home, cx));
    shell.update(cx, |shell, cx| shell.select(View::TalkBack, cx));
    frame(cx, handle);
    let text = |cx: &mut TestAppContext| {
        let chars = cx.update(|cx| fixture.read.read(cx).state_json(cx))["text_chars"].clone();
        chars.as_u64().unwrap()
    };
    cx.update_window(handle, |_, window, cx| {
        window.click("read.recent.play.0", cx)
    })
    .unwrap();
    frame(cx, handle);
    assert_eq!(text(cx), 16, "the earlier text is on the page");

    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("Pasted.".into()));
    cx.update_window(handle, |_, window, cx| window.click("read.paste", cx))
        .unwrap();
    frame(cx, handle);
    assert_eq!(text(cx), 7, "the pasted text takes its place");
}

#[gpui_kit::test]
fn every_page_says_what_a_drop_does_and_takes_it(cx: &mut TestAppContext) {
    use gpui_kit::{ExternalPaths, FileDropEvent, InputEvent as _, point, px};

    let (fixture, handle, shell) = read_aloud_shell(cx);
    let sound = file(&fixture, "talk.wav", "audio");
    let position = point(px(600.0), px(300.0));
    let entered = || FileDropEvent::Entered {
        position,
        paths: ExternalPaths(vec![sound.clone()].into()),
    };
    let drag = |cx: &mut TestAppContext, event: FileDropEvent| {
        cx.update_window(handle, |_, window, cx| {
            window.dispatch_event(event.to_platform_input(), cx);
            window.refresh();
        })
        .unwrap();
        frame(cx, handle);
    };
    let line = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, _| {
            let line = window.try_find("drop.text.line");
            line.and_then(|line| line.label().map(str::to_owned))
        })
        .unwrap()
    };
    for view in [View::Home, View::TalkBack, View::History, View::Settings] {
        shell.update(cx, |shell, cx| shell.select(view, cx));
        frame(cx, handle);
        assert_eq!(line(cx), None, "{view:?} at rest");
        drag(cx, entered());
        let shown = line(cx);
        assert_eq!(
            shown.as_deref(),
            Some("Turn talk.wav into text"),
            "{view:?}"
        );
        drag(cx, FileDropEvent::Exited);
        assert_eq!(line(cx), None, "{view:?} after the files left");
    }
    drag(cx, entered());
    drag(cx, FileDropEvent::Submit { position });
    assert_eq!(line(cx), None);
    assert_eq!(shell.read_with(cx, |shell, _| shell.active()), View::Manual);
    let queued = fixture
        .import
        .read_with(cx, |import, _| import.items().len());
    assert_eq!(queued, 1);
}

#[gpui_kit::test]
fn a_read_aloud_menu_floats_over_the_page_and_esc_closes_it(cx: &mut TestAppContext) {
    use crate::theme::space;
    use gpui_kit::px;

    let (_fixture, handle) = read_aloud_window(cx);
    cx.update_window(handle, |_, window, cx| window.click("read.model", cx))
        .unwrap();
    frame(cx, handle);
    let (row, chosen, last) = cx
        .update_window(handle, |_, window, _| {
            (
                window.find("read.model").bounds(),
                window.find("read.model.option.kokoro"),
                window.find("read.model.option.neutts"),
            )
        })
        .unwrap();
    assert!(chosen.visible() && last.visible());
    assert_eq!(chosen.selected(), Some(true));
    assert!(
        last.bounds().bottom() > row.top()
            && last.bounds().bottom() <= px(space::WINDOW_HEIGHT - space::SM),
        "the menu opens at its row and stays in the window"
    );

    cx.update_window(handle, |_, window, cx| window.press("escape", cx))
        .unwrap();
    frame(cx, handle);
    let (open, focused) = cx
        .update_window(handle, |_, window, _| {
            (
                window.try_find("read.model.list").is_some(),
                window.find("read.model").focused(),
            )
        })
        .unwrap();
    assert!(!open);
    assert_eq!(focused, Some(true));
}

/// The speed reads left of its track, and the slider gives the same words to the accessibility
/// tree, at rest, after a press, and after an arrow key.
#[gpui_kit::test]
fn the_speed_slider_reads_its_value_beside_the_track(cx: &mut TestAppContext) {
    let (_fixture, handle) = read_aloud_window(cx);
    let reading = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, _| {
            let shown = window.find("read.speed.value").label().map(str::to_owned);
            let value = window.find("read.speed").value().map(str::to_owned);
            assert_eq!(
                shown, value,
                "the reading and the accessibility value agree"
            );
            shown
        })
        .unwrap()
    };
    assert_eq!(reading(cx).as_deref(), Some("1.00\u{d7}"));
    cx.update_window(handle, |_, window, cx| window.click("read.speed", cx))
        .unwrap();
    frame(cx, handle);
    assert_eq!(
        reading(cx).as_deref(),
        Some("1.25\u{d7}"),
        "a press in the middle"
    );
    cx.update_window(handle, |_, window, cx| window.press("right", cx))
        .unwrap();
    frame(cx, handle);
    assert_eq!(
        reading(cx).as_deref(),
        Some("1.35\u{d7}"),
        "one step to the right"
    );
}

#[gpui_kit::test]
fn read_aloud_again_in_history_reads_the_text_in_talk_back(cx: &mut TestAppContext) {
    use crate::history::History;
    use crate::read_aloud::ReadRequest;
    use hushpen_store::history::{self, Row};

    let (fixture, handle, shell) = read_aloud_shell(cx);
    let read_row = |id: &str, text: &str| Row {
        id: id.to_owned(),
        created_at: 1_000,
        kind: "read".to_owned(),
        status: "completed".to_owned(),
        duration_ms: 2_000,
        model_id: Some("system".to_owned()),
        final_text: Some(text.to_owned()),
        insert_outcome: Some("none".to_owned()),
        source_name: Some("Default".to_owned()),
        ..Row::default()
    };
    history::save(
        &fixture.storage.database,
        &read_row("R", "Read me again."),
        &[],
    )
    .unwrap();
    let history = {
        let storage = Rc::clone(&fixture.storage);
        let controller = fixture._rig.controller.clone();
        cx.update_window(handle, move |_, window, cx| {
            cx.new(|cx| History::new(storage, controller, window, cx))
        })
        .unwrap()
    };
    shell.update(cx, |shell, cx| {
        shell.attach_history(history.clone(), cx);
        shell.select(View::History, cx);
    });
    history
        .update(cx, |history, cx| history.open("R", cx))
        .unwrap();
    frame(cx, handle);

    let button = gpui_kit::SharedString::from("history.read-again");
    cx.update_window(handle, move |_, window, cx| window.click(button, cx))
        .unwrap();
    frame(cx, handle);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active()),
        View::TalkBack
    );
    let read = cx.update(|cx| fixture.read.read(cx).state_json(cx));
    assert_eq!(read["text_chars"], 14);
    assert_eq!(read["playing"], true, "the text plays at once");

    // A read that Read aloud saved shows in History without a dictation in between.
    history::save(
        &fixture.storage.database,
        &read_row("S", "Saved next."),
        &[],
    )
    .unwrap();
    fixture.read.update(cx, |_, cx| cx.emit(ReadRequest::Saved));
    frame(cx, handle);
    let listed = history.read_with(cx, |history, _| history.rows().len());
    assert_eq!(listed, 2);
}
