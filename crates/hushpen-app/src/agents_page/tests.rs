use super::*;
use crate::shell::Shell;
use crate::theme::{self, space};
use crate::views::View;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, Bounds, Entity, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
};
use hushpen_store::data_dir::DataDir;
use std::sync::Mutex;

/// A server that keeps what it was asked.
#[derive(Default)]
struct Fake {
    asked: Mutex<Vec<String>>,
    requests: Mutex<Vec<Recent>>,
    skill: Mutex<Option<SkillState>>,
}

impl Fake {
    fn say(&self, what: impl Into<String>) {
        self.asked.lock().unwrap().push(what.into());
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

impl Server for Fake {
    fn address(&self) -> Result<String, String> {
        Ok("http://127.0.0.1:52814/v1".to_owned())
    }
    fn key(&self) -> Result<String, String> {
        Ok("a-made-up-key".to_owned())
    }
    fn new_key(&self) -> Result<(), String> {
        self.say("new key");
        Ok(())
    }
    fn test(&self, part: Part) -> Result<TestResult, String> {
        self.say(format!("test {}", part.key()));
        Ok(TestResult {
            answer: "Oat milk.".to_owned(),
            ms: 420,
        })
    }
    fn recent(&self, count: usize) -> Vec<Recent> {
        let rows = self.requests.lock().unwrap();
        rows.iter().take(count).cloned().collect()
    }
    fn clear(&self) -> Result<(), String> {
        self.requests.lock().unwrap().clear();
        Ok(())
    }
    fn skills(&self) -> Vec<(&'static str, SkillState)> {
        let state = self.skill.lock().unwrap().unwrap_or(SkillState::Missing);
        vec![("Shared", SkillState::Modified), ("Codex", state)]
    }
    fn install(&self, name: &str) -> Result<(), String> {
        self.say(format!("install {name}"));
        *self.skill.lock().unwrap() = Some(SkillState::Current);
        Ok(())
    }
    fn remove(&self, name: &str) -> Result<(), String> {
        self.say(format!("remove {name}"));
        *self.skill.lock().unwrap() = None;
        Ok(())
    }
    fn moved(&self) -> bool {
        false
    }
    fn ask_paused(&self) -> bool {
        false
    }
}

fn request(agent: &str, part: &'static str, code: u16) -> Recent {
    Recent {
        agent: agent.to_owned(),
        part,
        unix_ms: 1_767_000_000_000,
        ms: 420,
        code,
        done: code == 200,
    }
}

struct Window {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    page: Entity<AgentsPage>,
    storage: Rc<Storage>,
    server: Arc<Fake>,
    _folder: tempfile::TempDir,
}

fn open(cx: &mut TestAppContext) -> Window {
    cx.update(gpui_kit::init);
    cx.update(theme::install);
    let folder = tempfile::tempdir().unwrap();
    let storage =
        Rc::new(crate::storage::open(DataDir::open(folder.path().join("data")).unwrap()).unwrap());
    let server = Arc::new(Fake::default());
    let page = cx.new(|cx| AgentsPage::new(Rc::clone(&storage), server.clone(), cx));
    let (handle, shell) = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Shell::new(window, cx))
        })
        .expect("open test window")
    });
    shell.update(cx, |shell, cx| {
        shell.attach_storage(Rc::clone(&storage), cx);
        shell.attach_agents(page.clone(), cx);
    });
    storage.settings.set(ENABLED, json!(true)).unwrap();
    shell.update(cx, |shell, cx| shell.select(View::Agents, cx));
    let window = Window {
        handle,
        shell,
        page,
        storage,
        server,
        _folder: folder,
    };
    frame(cx, &window);
    window
}

fn frame(cx: &mut TestAppContext, window: &Window) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update_window(window.handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
    }
}

fn click(cx: &mut TestAppContext, window: &Window, id: &'static str) {
    cx.update_window(window.handle, |_, window, cx| window.click(id, cx))
        .unwrap();
    frame(cx, window);
}

fn label(cx: &mut TestAppContext, window: &Window, id: &'static str) -> Option<String> {
    cx.update_window(window.handle, |_, window, _| {
        let element = window.try_find(id);
        element.and_then(|element| element.label().map(str::to_owned))
    })
    .unwrap()
}

#[gpui_kit::test]
fn the_row_in_the_sidebar_follows_the_switch(cx: &mut TestAppContext) {
    let window = open(cx);
    assert_eq!(
        label(cx, &window, "sidebar.agents").as_deref(),
        Some("Agents")
    );
    window.storage.settings.set(ENABLED, json!(false)).unwrap();
    window
        .shell
        .update(cx, |shell, cx| shell.select(View::Home, cx));
    frame(cx, &window);
    assert_eq!(label(cx, &window, "sidebar.agents"), None);
    window
        .shell
        .update(cx, |shell, cx| shell.select(View::Agents, cx));
    let active = window.shell.read_with(cx, |shell, _| shell.active());
    assert_eq!(active, View::Home, "the page is away while it is off");
}

#[gpui_kit::test]
fn a_test_shows_the_answer_and_a_part_that_is_off_is_not_tested(cx: &mut TestAppContext) {
    let window = open(cx);
    click(cx, &window, "agents.test");
    assert_eq!(window.server.asked(), ["test transcribe"]);
    assert_eq!(
        label(cx, &window, "agents.answer").as_deref(),
        Some(r#"{ "text": "Oat milk." }"#)
    );
    assert_eq!(
        label(cx, &window, "agents.answer.time").as_deref(),
        Some("0.4 s")
    );
    // History is off at first.
    click(cx, &window, "agents.part.history");
    assert_eq!(
        label(cx, &window, "agents.part.heading").as_deref(),
        Some("Look in my history")
    );
    window.page.update(cx, |page, cx| page.test(cx));
    frame(cx, &window);
    assert!(window.server.asked().is_empty());
    click(cx, &window, "agents.allow.history");
    assert_eq!(
        window.storage.settings.get("agents.history"),
        Some(json!(true))
    );
    click(cx, &window, "agents.test");
    assert_eq!(window.server.asked(), ["test history"]);
}

#[gpui_kit::test]
fn the_key_hides_again_and_is_never_in_the_names_or_the_state(cx: &mut TestAppContext) {
    let window = open(cx);
    let shown = |cx: &mut TestAppContext| {
        window
            .page
            .read_with(cx, |page, _| page.shown_key.is_some())
    };
    click(cx, &window, "agents.key.reveal");
    assert!(shown(cx));
    let name = label(cx, &window, "agents.key").unwrap();
    let state = window.page.read_with(cx, |page, _| page.state_json());
    assert!(!name.contains("made-up") && !state.to_string().contains("made-up"));
    click(cx, &window, "agents.key.new");
    assert!(!shown(cx), "a new key starts hidden");
    assert_eq!(window.server.asked(), ["new key"]);
    click(cx, &window, "agents.key.reveal");
    window
        .shell
        .update(cx, |shell, cx| shell.select(View::Home, cx));
    assert!(!shown(cx), "leaving the page forgets it");
    window.page.update(cx, |page, cx| page.copy_key(cx));
    let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("a-made-up-key"));
}

#[gpui_kit::test]
fn the_list_says_who_what_and_how_it_ended_and_the_sheet_has_all(cx: &mut TestAppContext) {
    let window = open(cx);
    assert!(label(cx, &window, "agents.recent.none").is_some());
    *window.server.requests.lock().unwrap() = vec![
        request("Claude Code", "transcribe", 200),
        request("Claude Code", "history", 403),
        request("", "clean", 429),
        request("Hushpen test", "speak", 200),
        request("Codex", "ask", 503),
    ];
    cx.executor().advance_clock(LOOK * 2);
    frame(cx, &window);
    assert_eq!(
        label(cx, &window, "agents.recent.0.title").as_deref(),
        Some("Claude Code")
    );
    assert_eq!(
        label(cx, &window, "agents.recent.0.detail").as_deref(),
        Some("Turned speech into text, 0.4 s")
    );
    assert_eq!(
        label(cx, &window, "agents.recent.1.detail").as_deref(),
        Some("Asked for your history. Refused, it is off.")
    );
    assert_eq!(
        label(cx, &window, "agents.recent.3.title").as_deref(),
        Some("Your test")
    );
    assert_eq!(label(cx, &window, "agents.recent.4.title"), None);
    click(cx, &window, "agents.recent.all");
    assert_eq!(
        label(cx, &window, "agents.all.row.4.detail").as_deref(),
        Some("Asked to talk to you. It did not work.")
    );
    click(cx, &window, "agents.all.clear");
    assert!(label(cx, &window, "agents.all.none").is_some());
    click(cx, &window, "agents.all.done");
    assert!(label(cx, &window, "agents.recent.none").is_some());
}

#[gpui_kit::test]
fn a_skill_installs_and_goes_and_a_changed_one_is_left_alone(cx: &mut TestAppContext) {
    let window = open(cx);
    // Codex is the second one the server names, after the shared folder.
    click(cx, &window, "agents.skill.1.install");
    assert_eq!(window.server.asked(), ["install Codex"]);
    assert_eq!(
        label(cx, &window, "agents.skill.1.detail").as_deref(),
        Some("Up to date")
    );
    click(cx, &window, "agents.skill.1.remove");
    assert_eq!(window.server.asked(), ["remove Codex"]);
    assert!(label(cx, &window, "agents.skill.0.install").is_none());
    assert!(label(cx, &window, "agents.skill.0.remove").is_none());
}

#[test]
fn a_command_has_no_key_and_quotes_only_a_path_with_a_space() {
    assert_eq!(
        Part::Transcribe.command("/opt/hushpen"),
        "/opt/hushpen transcribe sample.wav"
    );
    assert_eq!(
        Part::Speak.command("/My Apps/hushpen"),
        "\"/My Apps/hushpen\" speak \"Hello, this is Hushpen.\""
    );
}
