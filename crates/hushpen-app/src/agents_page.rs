//! The Agents page: where a tool on this computer finds Hushpen, what it may do there, a test of
//! each part, the skill of each agent, and the requests of the last seven days. The server itself
//! is `crate::agents`.

pub mod panel;
#[cfg(test)]
mod tests;

use crate::agents::{self, Recent, SkillState, TestResult};
use crate::hook;
use crate::storage::Storage;
use gpui_kit::assets::IconName;
use gpui_kit::{App, AppContext as _, ClipboardItem, Context, FocusHandle, Task, Window};
use serde_json::{Value, json};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// The setting that puts the page in the sidebar and opens the address.
pub const ENABLED: &str = "agents.enabled";
/// How often the page looks for new requests while it is drawn.
const LOOK: Duration = Duration::from_secs(2);
/// How long a copy button shows its check.
const COPIED: Duration = Duration::from_millis(1500);
/// The rows the page shows of the recent requests, and the ones the sheet adds each time.
const FEW: usize = 4;
pub const MORE: usize = 50;

/// What a tool may ask Hushpen to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Transcribe,
    Speak,
    Clean,
    Ask,
    History,
}

impl Part {
    pub const ALL: [Part; 5] = [
        Part::Transcribe,
        Part::Speak,
        Part::Clean,
        Part::Ask,
        Part::History,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Part::Transcribe => "transcribe",
            Part::Speak => "speak",
            Part::Clean => "clean",
            Part::Ask => "ask",
            Part::History => "history",
        }
    }

    fn setting(self) -> String {
        format!("agents.{}", self.key())
    }

    pub fn name(self) -> &'static str {
        match self {
            Part::Transcribe => "Turn speech into text",
            Part::Speak => "Read text aloud",
            Part::Clean => "Clean up text",
            Part::Ask => "Ask me by voice",
            Part::History => "Look in my history",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Part::Transcribe => "A sound file in, the words out",
            Part::Speak => "Text in, a sound file out",
            Part::Clean => "Commas, filler words, spelling",
            Part::Ask => "Reads a question, hears your answer",
            Part::History => "Finds what you said before",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Part::Transcribe => IconName::Mic,
            Part::Speak => IconName::Speech,
            Part::Clean => IconName::PenLine,
            Part::Ask => IconName::MessageCircleQuestionMark,
            Part::History => IconName::Clock,
        }
    }

    /// Whether the part speaks, so it needs a voice model.
    pub fn speaks(self) -> bool {
        matches!(self, Part::Speak | Part::Ask)
    }

    /// The text the test sends, or the name of its sound file.
    fn sample(self) -> &'static str {
        match self {
            Part::Transcribe => "sample.wav",
            Part::Speak => "Hello, this is Hushpen.",
            Part::Clean => "um i think we should uh meet tomorrow.",
            Part::Ask => "What would you like to say?",
            Part::History => "oat milk",
        }
    }

    /// What a tool sends to `address`, as the page shows it.
    pub fn request(self, address: &str) -> String {
        let sample = self.sample();
        let (path, body) = match self {
            Part::Transcribe => ("audio/transcriptions", format!("file: {sample}")),
            Part::Speak => ("audio/speech", field("input", sample)),
            Part::Clean => ("clean", field("input", sample)),
            Part::Ask => ("ask", field("input", sample)),
            Part::History => ("history", field("query", sample)),
        };
        format!("POST {address}/{path}\n{body}")
    }

    /// The same request for a terminal. Hushpen itself sends it, so the key stays out of it.
    fn command(self, program: &str) -> String {
        let sample = self.sample();
        // Only a path with a space needs quotes, which PowerShell would not run as a command.
        let program = if program.contains(' ') {
            format!("\"{program}\"")
        } else {
            program.to_owned()
        };
        match self {
            // The program brings this sound, so there is no file to look for.
            Part::Transcribe => format!("{program} transcribe --sample"),
            _ => format!("{program} {} \"{sample}\"", self.key()),
        }
    }

    /// What the test got back, as the page shows it. The history test only counts.
    fn answer(self, answer: &str) -> String {
        match self {
            Part::Speak => "A sound file. You just heard it.".to_owned(),
            Part::History => format!("{answer}. An agent gets the ones that match."),
            _ => field("text", answer),
        }
    }

    /// Whether the page shows the answer itself, and not a sentence about it.
    fn answers_in_code(self) -> bool {
        !matches!(self, Part::Speak | Part::History)
    }

    /// What a request in the list did.
    fn done(key: &str) -> &'static str {
        match key {
            "transcribe" => "Turned speech into text",
            "speak" => "Read text aloud",
            "clean" => "Cleaned up text",
            "ask" => "Asked you by voice",
            "history" => "Looked in your history",
            "models" => "Asked what Hushpen can do",
            "health" => "Asked if Hushpen is there",
            _ => "Asked for something unknown",
        }
    }

    /// What a request in the list wanted when nothing was done for it.
    fn asked(key: &str) -> &'static str {
        match key {
            "transcribe" => "Asked for speech to text",
            "speak" => "Asked to read aloud",
            "clean" => "Asked to clean up text",
            "ask" => "Asked to talk to you",
            "history" => "Asked for your history",
            _ => Part::done(key),
        }
    }
}

/// JSON with one field, with the spaces that make it easy to read.
fn field(name: &str, text: &str) -> String {
    format!("{{ \"{name}\": {} }}", json!(text))
}

/// What one request did and how it ended: `Turned speech into text, 0.4 s`, or
/// `Asked for your history. Refused, it is off.`
pub fn outcome(row: &Recent) -> String {
    if row.done {
        return format!("{}, {}", Part::done(row.part), seconds(row.ms));
    }
    let why = match row.code {
        403 => "Refused, it is off.",
        400 | 404 | 413 => "Refused, unreadable.",
        429 => "Refused, busy.",
        _ => "It did not work.",
    };
    format!("{}. {why}", Part::asked(row.part))
}

pub fn seconds(ms: u64) -> String {
    #[expect(clippy::cast_precision_loss, reason = "a request is far below 2^52 ms")]
    let seconds = ms as f64 / 1000.0;
    format!("{seconds:.1} s")
}

/// Who asked. The name is what the tool says it is.
pub fn who(row: &Recent) -> String {
    match row.agent.trim() {
        "Hushpen test" => "Your test".to_owned(),
        "Hushpen CLI" => "The hushpen command".to_owned(),
        "" => "No name".to_owned(),
        name => name.to_owned(),
    }
}

/// The server as the page uses it. Tests and pictures put their own in its place.
pub trait Server: Send + Sync {
    fn address(&self) -> Result<String, String> {
        agents::status()
    }
    fn key(&self) -> Result<String, String> {
        agents::key()
    }
    fn new_key(&self) -> Result<(), String> {
        agents::rotate_key()
    }
    fn test(&self, part: Part) -> Result<TestResult, String> {
        agents::test_part(part.key())
    }
    fn recent(&self, count: usize) -> Vec<Recent> {
        // A page of the log has at most 100 rows.
        let mut rows = Vec::new();
        while rows.len() < count {
            let page = agents::recent_page(rows.len(), (count - rows.len()).min(100));
            if page.is_empty() {
                break;
            }
            rows.extend(page);
        }
        rows
    }
    fn clear(&self) -> Result<(), String> {
        agents::clear_recent()
    }
    fn skills(&self) -> Vec<(&'static str, SkillState)> {
        let skills = agents::skills().into_iter();
        skills.map(|skill| (skill.name, skill.state)).collect()
    }
    fn install(&self, name: &str) -> Result<(), String> {
        agents::install(name)
    }
    fn remove(&self, name: &str) -> Result<(), String> {
        agents::remove(name)
    }
    fn moved(&self) -> bool {
        agents::port_changed()
    }
    fn ask_paused(&self) -> bool {
        agents::ask_paused()
    }
}

/// The server of this app.
pub struct Local;
impl Server for Local {}

/// What the server said last.
#[derive(Clone)]
struct Seen {
    address: Result<String, String>,
    recent: Vec<Recent>,
    skills: Vec<(&'static str, SkillState)>,
    moved: bool,
    ask_paused: bool,
}

/// The controls of the page, in the order of Tab.
pub(crate) struct Focus {
    pub address: FocusHandle,
    pub reveal: FocusHandle,
    pub key: FocusHandle,
    pub new_key: FocusHandle,
    pub rows: [FocusHandle; 5],
    pub switches: [FocusHandle; 5],
    pub command: FocusHandle,
    pub test: FocusHandle,
    pub voice: FocusHandle,
    pub skills: [[FocusHandle; 2]; 6],
    pub all: FocusHandle,
    pub clear: FocusHandle,
    pub clear_all: FocusHandle,
    pub more: FocusHandle,
    pub close: FocusHandle,
    pub sheet: FocusHandle,
}

pub struct AgentsPage {
    storage: Rc<Storage>,
    server: Arc<dyn Server>,
    seen: Option<Seen>,
    /// The next look at the server. While the page is not drawn nobody asks for one.
    look: Option<Task<()>>,
    part: Part,
    /// The key, only while the user wants to see it. It is never logged or stored here longer.
    shown_key: Option<String>,
    /// The copy button that shows its check, and the task that takes it back.
    copied: Option<(&'static str, Task<()>)>,
    testing: Option<Part>,
    result: Option<(Part, Result<TestResult, String>)>,
    /// The skill that is written or removed now.
    working: Option<&'static str>,
    problem: Option<String>,
    /// How many rows the sheet of all requests asks for, while it is open.
    sheet: Option<usize>,
    pub(crate) focus: Focus,
}

impl AgentsPage {
    pub fn new(storage: Rc<Storage>, server: Arc<dyn Server>, cx: &mut Context<Self>) -> Self {
        let handle = || cx.focus_handle().tab_stop(true);
        Self {
            storage,
            server,
            seen: None,
            look: None,
            part: Part::Transcribe,
            shown_key: None,
            copied: None,
            testing: None,
            result: None,
            working: None,
            problem: None,
            sheet: None,
            focus: Focus {
                address: handle(),
                reveal: handle(),
                key: handle(),
                new_key: handle(),
                rows: std::array::from_fn(|_| handle()),
                switches: std::array::from_fn(|_| handle()),
                command: handle(),
                test: handle(),
                voice: handle(),
                skills: std::array::from_fn(|_| [handle(), handle()]),
                all: handle(),
                clear: handle(),
                clear_all: handle(),
                more: handle(),
                close: handle(),
                sheet: cx.focus_handle(),
            },
        }
    }

    /// Looks at the server now and once more a little later. The page asks for it each time it is
    /// drawn, so the looks stop by themselves while the window is hidden.
    pub(crate) fn watch(&mut self, cx: &mut Context<Self>) {
        if self.look.is_none() {
            self.look_now(cx);
        }
    }

    fn look_now(&mut self, cx: &mut Context<Self>) {
        let (server, count) = (Arc::clone(&self.server), self.sheet.unwrap_or(FEW));
        let seen = cx.background_spawn(async move {
            Seen {
                address: server.address(),
                recent: server.recent(count),
                skills: server.skills(),
                moved: server.moved(),
                ask_paused: server.ask_paused(),
            }
        });
        self.look = Some(cx.spawn(async move |this, cx| {
            let seen = seen.await;
            let _ = this.update(cx, |me, cx| {
                me.seen = Some(seen);
                cx.notify();
            });
            cx.background_executor().timer(LOOK).await;
            let _ = this.update(cx, |me, cx| {
                me.look = None;
                cx.notify();
            });
        }));
    }

    /// Forgets what must not outlive a visit: the key, what a test heard, and an open sheet.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.shown_key = None;
        self.result = None;
        self.problem = None;
        self.sheet = None;
        cx.notify();
    }

    pub fn part(&self) -> Part {
        self.part
    }

    pub fn pick(&mut self, part: Part, cx: &mut Context<Self>) {
        if self.part != part {
            self.part = part;
            self.result = None;
            cx.notify();
        }
    }

    pub fn may(&self, part: Part) -> bool {
        self.storage.settings.get(&part.setting()) == Some(Value::Bool(true))
    }

    pub fn allow(&mut self, part: Part, on: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let saved = self.storage.settings.set(&part.setting(), json!(on));
        if let Err(error) = &saved {
            self.problem = Some(format!("The choice could not be saved: {error}"));
        } else {
            self.problem = None;
            self.pick(part, cx);
            self.result = None;
            self.look_now(cx);
        }
        cx.notify();
        saved.map_err(|error| error.to_string())
    }

    fn address(&self) -> Option<&str> {
        self.seen.as_ref()?.address.as_deref().ok()
    }

    /// Why there is no address, such as a port that did not open.
    fn no_address(&self) -> Option<&str> {
        self.seen
            .as_ref()?
            .address
            .as_ref()
            .err()
            .map(String::as_str)
    }

    fn copy(&mut self, button: &'static str, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let back = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |me, cx| {
                me.copied = None;
                cx.notify();
            });
        });
        self.copied = Some((button, back));
        cx.notify();
    }

    fn was_copied(&self, button: &str) -> bool {
        self.copied.as_ref().is_some_and(|(at, _)| *at == button)
    }

    pub fn copy_address(&mut self, cx: &mut Context<Self>) {
        if let Some(address) = self.address().map(str::to_owned) {
            self.copy("address", address, cx);
        }
    }

    pub fn copy_key(&mut self, cx: &mut Context<Self>) {
        match self.server.key() {
            Ok(key) => self.copy("key", key, cx),
            Err(error) => self.fail(error, cx),
        }
    }

    pub fn copy_command(&mut self, cx: &mut Context<Self>) {
        let program = std::env::current_exe()
            .ok()
            .and_then(|path| path.to_str().map(str::to_owned))
            .unwrap_or_else(|| "hushpen".to_owned());
        self.copy("command", self.part.command(&program), cx);
    }

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.problem = Some(error);
        cx.notify();
    }

    pub fn toggle_key(&mut self, cx: &mut Context<Self>) {
        if self.shown_key.take().is_none() {
            match self.server.key() {
                Ok(key) => self.shown_key = Some(key),
                Err(error) => self.problem = Some(error),
            }
        }
        cx.notify();
    }

    /// The old key stops working at once.
    pub fn new_key(&mut self, cx: &mut Context<Self>) {
        self.shown_key = None;
        self.problem = self.server.new_key().err();
        hook::record_event("agents", "new-key");
        cx.notify();
    }

    /// Sends the sample of the picked part to the server, as a tool does.
    pub fn test(&mut self, cx: &mut Context<Self>) {
        if self.testing.is_some() || !self.may(self.part) {
            return;
        }
        let (server, part) = (Arc::clone(&self.server), self.part);
        self.testing = Some(part);
        self.result = None;
        let answer = cx.background_spawn(async move { server.test(part) });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |me, cx| {
                me.testing = None;
                // The user may look at another part by now.
                if me.part == part {
                    me.result = Some((part, answer));
                }
                me.look_now(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Writes the skill of `name`, or takes it away.
    pub fn set_skill(&mut self, name: &'static str, install: bool, cx: &mut Context<Self>) {
        if self.working.is_some() {
            return;
        }
        self.working = Some(name);
        let server = Arc::clone(&self.server);
        let done = cx.background_spawn(async move {
            if install {
                server.install(name)
            } else {
                server.remove(name)
            }
        });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |me, cx| {
                me.working = None;
                me.problem = done.err();
                me.look_now(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.problem = self.server.clear().err();
        if self.problem.is_none()
            && let Some(seen) = &mut self.seen
        {
            seen.recent.clear();
        }
        self.look_now(cx);
        cx.notify();
    }

    pub fn open_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet = Some(MORE);
        self.look_now(cx);
        window.focus(&self.focus.close, cx);
        cx.notify();
    }

    fn show_more(&mut self, cx: &mut Context<Self>) {
        if let Some(count) = &mut self.sheet {
            *count += MORE;
            self.look_now(cx);
            cx.notify();
        }
    }

    pub fn close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet = None;
        window.focus(&self.focus.all, cx);
        cx.notify();
    }

    /// What the test hook sees. The key is never in it, nor what a test heard.
    pub fn state_json(&self) -> Value {
        json!({
            "part": self.part.key(),
            "address": self.address(),
            "key_shown": self.shown_key.is_some(),
            "testing": self.testing.map(Part::key),
            "tested": self.result.as_ref().map(|(_, result)| result.is_ok()),
            "recent": self.seen.as_ref().map(|seen| seen.recent.len()),
            "problem": self.problem,
        })
    }
}

/// Whether the switch in Settings is on.
pub fn enabled(storage: &Storage) -> bool {
    storage.settings.get(ENABLED) == Some(Value::Bool(true))
}

/// A press that changes the page.
fn act(
    page: &gpui_kit::Entity<AgentsPage>,
    change: impl Fn(&mut AgentsPage, &mut Context<AgentsPage>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let page = page.clone();
    move |_, cx| page.update(cx, |page, cx| change(page, cx))
}
