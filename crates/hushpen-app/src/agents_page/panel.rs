//! The Agents page as the user sees it: the address and the key on top, the parts with a test
//! beside them, then the agents beside the recent requests, and the sheet of all requests.

use super::{AgentsPage, MORE, Part, act, outcome, seconds, who};
use crate::agents::{Recent, SkillState};
use crate::history::day;
use crate::home::tabular;
use crate::read_aloud::ReadAloud;
use crate::shell::Shell;
use crate::theme::{
    self, BODY, Palette, SECONDARY, StyledType as _, TOOLBAR_TITLE, radius, size, space,
};
use crate::ui::{self, Kind, Notice};
use crate::views::View;
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div,
    px, svg,
};

const SCOPE: &str = "agents";
/// The card of the parts, and one of its rows.
const PARTS: f32 = 290.0;
const PART_ROW: f32 = 48.0;
/// The card beside it is as high, also while it has less to show.
const BESIDE: f32 = 293.0;
/// Over the titles of both, so they stand as deep as the titles of the lists under them.
const HEAD: f32 = 21.0;
const STRIP: f32 = 52.0;
/// A row of the two lists at the bottom.
const LIST_ROW: f32 = 48.0;
/// Under this width of the page the buttons of a part stand under its name.
const ROOM_FOR_BUTTONS: f32 = 800.0;
/// The line over the sheet, which also says how far a name can be trusted.
const ALL_ABOUT: &str = "The last 7 days. Tools give their own names, so a name can be wrong.";
const DOTS: &str =
    "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

fn id(name: &str) -> SharedString {
    hook::id(SCOPE, name)
}

pub fn render(
    page: &Entity<AgentsPage>,
    read: Option<&Entity<ReadAloud>>,
    shell: &Entity<Shell>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    page.update(cx, |page, cx| page.watch(cx));
    let palette = theme::palette(cx);
    let roomy = f32::from(crate::window_chrome::page_width(window)) >= ROOM_FOR_BUTTONS;
    let shown = motion::change(
        id("part.shown"),
        page.read(cx).part(),
        motion::FAST,
        window,
        cx,
    );
    let no_voice = read.is_some_and(|read| read.read(cx).needs_model());
    let needs_voice = no_voice && page.read(cx).part().speaks();
    div()
        .id(id("view"))
        .test_support()
        .flex()
        .flex_col()
        .gap(px(size::CARD_GAP))
        .w_full()
        .child(strip(palette, page, cx))
        .children(notices(palette, page, cx))
        .child(
            div()
                .flex()
                .gap(px(size::CARD_GAP))
                .w_full()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .w(px(PARTS))
                        .child(parts(palette, page, no_voice, cx)),
                )
                .child(div().flex().flex_1().min_w_0().child(part(
                    palette,
                    page,
                    shell,
                    needs_voice,
                    roomy,
                    shown,
                    cx,
                ))),
        )
        .child(
            div()
                .flex()
                .gap(px(size::CARD_GAP))
                .w_full()
                .child(half(skills(palette, page, cx)))
                .child(half(recent(palette, page, cx))),
        )
        .into_any_element()
}

/// One of two cards side by side, as high as the other one.
fn half(card: AnyElement) -> impl IntoElement {
    div().flex().flex_1().min_w_0().child(card)
}

/// The address and the key on one line.
fn strip(palette: Palette, page: &Entity<AgentsPage>, cx: &App) -> AnyElement {
    let me = page.read(cx);
    let muted = || {
        ui::title(palette)
            .text_color(palette.label_secondary)
            .truncate()
    };
    let address = me.address().unwrap_or("Starting\u{2026}").to_owned();
    let (key, name, tip) = match &me.shown_key {
        Some(key) => (key.clone(), "Hide the key", "Hide"),
        None => (DOTS.to_owned(), "Show the key", "Show"),
    };
    let copy = |name: &'static str,
                label: &'static str,
                focus: &FocusHandle,
                press: fn(&mut AgentsPage, &mut Context<AgentsPage>)| {
        ui::swap_icon_button(
            palette,
            id(&format!("{name}.copy")),
            [IconName::Copy, IconName::Check],
            me.was_copied(name),
            label,
            if me.was_copied(name) {
                "Copied"
            } else {
                "Copy"
            },
            focus,
            act(page, press),
        )
    };
    ui::group_frame(id("strip"), palette)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .w_full()
                .h(px(STRIP))
                .px(px(size::ROW_PADDING))
                .child(ui::title(palette).flex_none().child("Address"))
                .child(
                    muted()
                        .id(id("address"))
                        .test_support()
                        .aria_label(address.clone())
                        .flex_none()
                        .child(address),
                )
                .child(copy(
                    "address",
                    "Copy the address",
                    &me.focus.address,
                    AgentsPage::copy_address,
                ))
                .child(div().w(px(space::MD)).flex_none())
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .justify_end()
                        .gap(px(space::SM))
                        .child(ui::title(palette).flex_none().child("Key"))
                        .child(
                            // The name says only whether it shows, so no tool that reads the
                            // window gets the key with it.
                            muted()
                                .id(id("key"))
                                .test_support()
                                .aria_label(if me.shown_key.is_some() {
                                    "The key is shown"
                                } else {
                                    "The key is hidden"
                                })
                                .min_w_0()
                                .child(key),
                        ),
                )
                .child(ui::swap_icon_button(
                    palette,
                    id("key.reveal"),
                    [IconName::Eye, IconName::EyeOff],
                    me.shown_key.is_some(),
                    name,
                    tip,
                    &me.focus.reveal,
                    act(page, AgentsPage::toggle_key),
                ))
                .child(copy(
                    "key",
                    "Copy the key",
                    &me.focus.key,
                    AgentsPage::copy_key,
                ))
                .child(ui::button(
                    palette,
                    id("key.new"),
                    "New Key",
                    Kind::Plain,
                    Some(&me.focus.new_key),
                    me.address().is_some(),
                    act(page, AgentsPage::new_key),
                )),
        )
        .into_any_element()
}

/// What needs the user: no address, a moved one, or what went wrong last.
fn notices(palette: Palette, page: &Entity<AgentsPage>, cx: &App) -> Option<AnyElement> {
    let me = page.read(cx);
    let moved = me.seen.as_ref().is_some_and(|seen| seen.moved).then(|| {
        "Another app took the old address, so the address and the key are new. Agents with the skill find them by themselves."
            .to_owned()
    });
    let rows: Vec<AnyElement> = [
        (me.no_address().map(str::to_owned), Notice::Alert, "off"),
        (me.problem.clone(), Notice::Alert, "problem"),
        (moved, Notice::Info, "moved"),
    ]
    .into_iter()
    .filter_map(|(text, kind, name)| {
        text.map(|text| ui::notice_row(palette, id(name), text, kind, None))
    })
    .collect();
    (!rows.is_empty()).then(|| ui::group(id("notices"), palette, rows).into_any_element())
}

fn heading(palette: Palette, name: &str, text: &'static str) -> impl IntoElement + use<> {
    div()
        .id(id(name))
        .test_support()
        .role(Role::Heading)
        .aria_label(text)
        .text_token(TOOLBAR_TITLE)
        .text_color(palette.label)
        .truncate_tight()
        .child(text)
}

/// The five parts with their switches. The picked one is explained in the card beside them. A
/// part that speaks is off and stays so until there is a voice.
fn parts(palette: Palette, page: &Entity<AgentsPage>, no_voice: bool, cx: &App) -> AnyElement {
    let me = page.read(cx);
    let rows = Part::ALL.into_iter().enumerate().map(|(index, part)| {
        let row = id(&format!("part.{}", part.key()));
        let works = !(no_voice && part.speaks());
        let (picked, on) = (me.part() == part, works && me.may(part));
        let fill = div().absolute().inset_0().rounded(px(radius::SELECTION));
        let pick = act(page, move |page, cx| page.pick(part, cx));
        let allow = act(page, move |page, cx| {
            // What went wrong shows over the cards.
            let _ = page.allow(part, !on, cx);
        });
        div()
            .id(row.clone())
            .test_support()
            .role(Role::RadioButton)
            .aria_label(part.name())
            .aria_toggled(if picked {
                Toggled::True
            } else {
                Toggled::False
            })
            .relative()
            .track_focus(&me.focus.rows[index])
            .focus_visible(move |style| style.bg(palette.focus()))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::MD - space::XXS))
            .h(px(PART_ROW))
            .mx(px(space::SM))
            .px(px(size::ROW_PADDING - space::SM))
            .rounded(px(radius::SELECTION))
            .cursor_pointer()
            .child(if picked {
                fill.bg(palette.selection)
            } else {
                fill
            })
            .child(ui::hover_fill(&row, palette.hover(), radius::SELECTION))
            .on_click(move |_, window, cx| pick(window, cx))
            .child(
                svg()
                    .path(part.icon().path())
                    .size(px(size::NAV_ICON))
                    .flex_none()
                    .text_color(palette.label_secondary),
            )
            .child(
                ui::title(palette)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(part.name()),
            )
            .child(div().flex_none().child(ui::switch(
                palette.in_row(picked),
                id(&format!("allow.{}", part.key())),
                part.name(),
                on,
                works,
                &me.focus.switches[index],
                move |window, cx| {
                    cx.stop_propagation();
                    allow(window, cx)
                },
            )))
    });
    ui::group_frame(id("parts"), palette)
        .pb(px(space::SM))
        .child(
            div()
                .flex_none()
                .px(px(size::ROW_PADDING))
                .pt(px(HEAD))
                .pb(px(space::SM))
                .child(heading(palette, "parts.heading", "What they may do")),
        )
        .children(rows)
        .into_any_element()
}

/// What a tool sends for the picked part and what it gets back, with a test of it.
fn part(
    palette: Palette,
    page: &Entity<AgentsPage>,
    shell: &Entity<Shell>,
    needs_voice: bool,
    roomy: bool,
    shown: f32,
    cx: &App,
) -> AnyElement {
    let me = page.read(cx);
    let part = me.part();
    let testing = me.testing == Some(part);
    let on = me.may(part);
    let buttons = (!needs_voice).then(|| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::SM))
            .child(ui::wide_button(
                palette,
                id("command.copy"),
                if me.was_copied("command") {
                    "Copied"
                } else {
                    "Copy as Command"
                },
                if me.was_copied("command") {
                    IconName::Check
                } else {
                    IconName::Terminal
                },
                156.0,
                Kind::Plain,
                Some(&me.focus.command),
                true,
                act(page, AgentsPage::copy_command),
            ))
            .child(ui::wide_button(
                palette,
                id("test"),
                if testing { "Testing" } else { "Test" },
                IconName::Play,
                86.0,
                Kind::Default,
                Some(&me.focus.test),
                on && me.testing.is_none() && me.address().is_some(),
                act(page, AgentsPage::test),
            ))
    });
    let (beside, under) = if roomy {
        (buttons, None)
    } else {
        (None, buttons)
    };
    let head = div()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .w_full()
        .child(
            ui::text_column()
                .gap(px(space::XS))
                .child(heading(palette, "part.heading", part.name()))
                .child(
                    ui::title(palette)
                        .text_color(palette.label_secondary)
                        .child(part.about()),
                ),
        )
        .children(beside);
    let body = if needs_voice {
        get_a_voice(palette, me, shell)
    } else {
        talk(palette, me, part, testing, on, cx)
    };
    ui::group_frame(id("part"), palette)
        .min_h(px(BESIDE))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(space::MD))
                .w_full()
                .px(px(size::ROW_PADDING))
                .pt(px(HEAD))
                .pb(px(size::CARD_GAP))
                .opacity(shown)
                .child(head)
                .children(under)
                .child(body),
        )
        .into_any_element()
}

/// The request and the answer.
fn talk(
    palette: Palette,
    me: &AgentsPage,
    part: Part,
    testing: bool,
    on: bool,
    cx: &App,
) -> AnyElement {
    let code_font = theme::code_font(cx);
    let caption = |text: &'static str, end: Option<String>| {
        div()
            .flex()
            .w_full()
            .justify_between()
            .text_token(SECONDARY)
            .text_color(palette.label_secondary)
            .child(text)
            .children(end.map(|end| {
                div()
                    .id(id("answer.time"))
                    .test_support()
                    .aria_label(end.clone())
                    .font_features(tabular())
                    .child(end)
            }))
    };
    let block = |name: &str, text: String, tone, code: bool| {
        let block = div()
            .id(id(name))
            .test_support()
            .role(Role::Status)
            .aria_label(text.clone())
            .w_full()
            .px(px(space::MD))
            .py(px(space::SM + space::XXS))
            .rounded(px(radius::BUTTON))
            .bg(palette.control)
            .text_token(BODY)
            .text_color(tone);
        let block = if code {
            block.text_token(SECONDARY).font_family(code_font.clone())
        } else {
            block
        };
        block.child(text)
    };
    let result = me.result.as_ref().filter(|(at, _)| *at == part);
    let paused = part == Part::Ask && me.seen.as_ref().is_some_and(|seen| seen.ask_paused);
    let code = matches!(result, Some((_, Ok(_)))) && part.answers_in_code();
    let (answer, tone, time) = match result {
        Some((_, Ok(result))) => (
            part.answer(&result.answer),
            palette.label,
            Some(seconds(result.ms)),
        ),
        Some((_, Err(error))) => (error.clone(), palette.error, None),
        None if !on => (
            "This is off, so an agent is refused. Turn it on to test it.".to_owned(),
            palette.label_secondary,
            None,
        ),
        None if paused => (
            "Three questions got no answer, so agents cannot ask now. Turn this off and on to allow it again."
                .to_owned(),
            palette.label_secondary,
            None,
        ),
        None if testing => (
            "Waiting for the answer\u{2026}".to_owned(),
            palette.label_secondary,
            None,
        ),
        None => (
            "Press Test to see it.".to_owned(),
            palette.label_secondary,
            None,
        ),
    };
    let address = me.address().unwrap_or("http://127.0.0.1/v1");
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS + space::XXS))
        .w_full()
        .child(caption("What an agent sends", None))
        .child(block("request", part.request(address), palette.label, true))
        .child(div().h(px(space::XXS)))
        .child(caption("What it gets back", time))
        .child(block("answer", answer, tone, code))
        .into_any_element()
}

/// In place of the test while no voice model is on this computer.
fn get_a_voice(palette: Palette, me: &AgentsPage, shell: &Entity<Shell>) -> AnyElement {
    let shell = shell.clone();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(space::SM))
        .child(heading(palette, "voice.heading", "First, get a voice"))
        .child(
            div()
                .text_token(BODY)
                .text_color(palette.label_secondary)
                .text_center()
                .pb(px(space::XS))
                .child("One download. Then agents can read text aloud and ask you by voice."),
        )
        .child(ui::button(
            palette,
            id("voice.get"),
            "Choose a Voice",
            Kind::Default,
            Some(&me.focus.voice),
            true,
            move |_, cx| shell.update(cx, |shell, cx| shell.select(View::TalkBack, cx)),
        ))
        .into_any_element()
}

/// A card with a title, buttons beside it, and rows with lines between them.
fn list_card(
    palette: Palette,
    name: &str,
    title: &'static str,
    buttons: Vec<AnyElement>,
    rows: Vec<AnyElement>,
) -> AnyElement {
    let mut card = ui::group_frame(id(name), palette)
        .pb(px(space::XS + space::XXS))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(space::SM))
                .w_full()
                .h(px(size::BUTTON_HEIGHT + space::LG + space::SM))
                .px(px(size::ROW_PADDING))
                .pt(px(space::SM))
                .child(div().flex_1().min_w_0().child(heading(
                    palette,
                    &format!("{name}.heading"),
                    title,
                )))
                .children(buttons),
        );
    for row in rows {
        card = card.child(ui::line(palette)).child(row);
    }
    card.into_any_element()
}

fn list_row(
    palette: Palette,
    row: SharedString,
    name: String,
    detail: String,
    end: impl IntoElement,
) -> AnyElement {
    let detail_id = SharedString::from(format!("{row}.detail"));
    ui::row(palette)
        .min_h(px(LIST_ROW))
        .id(row.clone())
        .test_support()
        .child(ui::named_lines(
            palette,
            format!("{row}.title").into(),
            name,
            Some((detail_id, detail)),
        ))
        .child(div().flex_none().child(end))
        .into_any_element()
}

/// The agents found on this computer, each with the skill that tells it how to use Hushpen.
fn skills(palette: Palette, page: &Entity<AgentsPage>, cx: &App) -> AnyElement {
    let me = page.read(cx);
    let seen = me.seen.as_ref().map_or(&[][..], |seen| &seen.skills);
    let row = |(index, (name, state)): (usize, &(&'static str, SkillState))| {
        let (name, state) = (*name, *state);
        let shared = name == "Shared";
        let detail = match state {
            _ if me.working == Some(name) => "Working\u{2026}",
            SkillState::Missing if shared => "A folder that many agents read",
            SkillState::Missing => "No Hushpen skill yet",
            SkillState::Current => "Up to date",
            SkillState::Outdated => "New Hushpen skill ready",
            SkillState::Modified => "You changed this skill. Check it by hand.",
        };
        let focus = &me.focus.skills[index.min(me.focus.skills.len() - 1)];
        let free = me.working.is_none();
        let install = |label: &'static str, icon| {
            ui::wide_button(
                palette,
                id(&format!("skill.{index}.install")),
                label,
                icon,
                88.0,
                Kind::Plain,
                Some(&focus[0]),
                free,
                act(page, move |page, cx| page.set_skill(name, true, cx)),
            )
            .into_any_element()
        };
        let end = match state {
            SkillState::Missing => install("Install", IconName::Download),
            SkillState::Outdated => install("Update", IconName::RefreshCw),
            SkillState::Modified => div().into_any_element(),
            SkillState::Current => div()
                .flex()
                .items_center()
                .gap(px(space::XS + space::XXS))
                .text_token(BODY)
                .text_color(palette.label_secondary)
                .child(
                    svg()
                        .path(IconName::Check.path())
                        .size(px(size::QUIET_ICON))
                        .flex_none()
                        .text_color(palette.label_secondary),
                )
                .child("Installed")
                .child(ui::icon_button_enabled(
                    palette,
                    id(&format!("skill.{index}.remove")),
                    IconName::Trash,
                    format!("Remove the skill from {name}"),
                    "Remove",
                    &focus[1],
                    free,
                    act(page, move |page, cx| page.set_skill(name, false, cx)),
                ))
                .into_any_element(),
        };
        let shown = if shared { "All other agents" } else { name };
        list_row(
            palette,
            id(&format!("skill.{index}")),
            shown.to_owned(),
            detail.to_owned(),
            end,
        )
    };
    let mut rows: Vec<AnyElement> = Vec::new();
    // The agents first, and the folder for all the others after them.
    let order = |shared: bool| {
        seen.iter()
            .enumerate()
            .filter(move |(_, (name, _))| (*name == "Shared") == shared)
    };
    rows.extend(order(false).map(row));
    if rows.is_empty() && !seen.is_empty() {
        rows.push(ui::notice_row(
            palette,
            id("skills.none"),
            "Claude Code, Codex and Cursor show here once they are on this computer.".to_owned(),
            Notice::Info,
            None,
        ));
    }
    rows.extend(order(true).map(row));
    list_card(palette, "skills", "Your agents", Vec::new(), rows)
}

fn recent_row(palette: Palette, row: SharedString, request: &Recent, time: String) -> AnyElement {
    let end = div()
        .id(SharedString::from(format!("{row}.time")))
        .test_support()
        .aria_label(time.clone())
        .text_token(SECONDARY)
        .text_color(palette.label_secondary)
        .font_features(tabular())
        .child(time);
    list_row(palette, row, who(request), outcome(request), end)
}

fn when(request: &Recent) -> i64 {
    i64::try_from(request.unix_ms).unwrap_or(0)
}

/// The newest requests, with the way to all of them.
fn recent(palette: Palette, page: &Entity<AgentsPage>, cx: &App) -> AnyElement {
    let me = page.read(cx);
    let seen = me.seen.as_ref().map_or(&[][..], |seen| &seen.recent);
    let today = day::today();
    let mut rows: Vec<AnyElement> = seen
        .iter()
        .take(super::FEW)
        .enumerate()
        .map(|(index, request)| {
            let (at, full) = (when(request), day::with_time(when(request), today));
            // The day says nothing for a request of today.
            let time = if day::of(at) == today {
                full.rsplit(", ").next().unwrap_or(&full).to_owned()
            } else {
                full
            };
            recent_row(
                palette,
                hook::indexed(SCOPE, "recent", index),
                request,
                time,
            )
        })
        .collect();
    if rows.is_empty() {
        rows.push(ui::notice_row(
            palette,
            id("recent.none"),
            "Nothing yet. Requests show here.".to_owned(),
            Notice::Info,
            None,
        ));
    }
    let buttons = if seen.is_empty() {
        Vec::new()
    } else {
        let open = page.clone();
        vec![
            clear_button(palette, page, &me.focus.clear, "recent.clear"),
            ui::button(
                palette,
                id("recent.all"),
                "See All",
                Kind::Plain,
                Some(&me.focus.all),
                true,
                move |window, cx| open.update(cx, |page, cx| page.open_all(window, cx)),
            )
            .into_any_element(),
        ]
    };
    list_card(palette, "recent", "Recent requests", buttons, rows)
}

fn clear_button(
    palette: Palette,
    page: &Entity<AgentsPage>,
    focus: &FocusHandle,
    name: &str,
) -> AnyElement {
    ui::button(
        palette,
        id(name),
        "Clear",
        Kind::Plain,
        Some(focus),
        true,
        act(page, AgentsPage::clear),
    )
    .into_any_element()
}

/// The sheet with the requests of the last seven days.
pub fn sheet(page: &Entity<AgentsPage>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let count = page.read(cx).sheet?;
    let arrival = motion::enter(id("all.arrival"), motion::BASE, window, cx);
    let place = ui::scroll_handle(id("all.place"), window, cx);
    let palette = theme::palette(cx);
    let close = {
        let page = page.clone();
        move |window: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| page.close_all(window, cx));
        }
    };
    let on_key = {
        let close = close.clone();
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key.as_str() == "escape" {
                close(window, cx);
                cx.stop_propagation();
            }
        }
    };
    let me = page.read(cx);
    let seen = me.seen.as_ref().map_or(&[][..], |seen| &seen.recent);
    let today = day::today();
    let mut rows: Vec<AnyElement> = seen
        .iter()
        .enumerate()
        .map(|(index, request)| {
            let time = day::with_time(when(request), today);
            recent_row(
                palette,
                hook::indexed(SCOPE, "all.row", index),
                request,
                time,
            )
        })
        .collect();
    if rows.is_empty() {
        rows.push(ui::notice_row(
            palette,
            id("all.none"),
            "Nothing in the last 7 days.".to_owned(),
            Notice::Info,
            None,
        ));
    }
    let more = (seen.len() >= count).then(|| {
        div()
            .flex()
            .justify_center()
            .child(ui::button(
                palette,
                id("all.more"),
                "Show More",
                Kind::Plain,
                Some(&me.focus.more),
                true,
                act(page, AgentsPage::show_more),
            ))
            .into_any_element()
    });
    let header = div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(heading(palette, "all.heading", "All requests"))
        .child(ui::secondary(palette).child(ALL_ABOUT));
    let mut body = vec![ui::group(id("all.list"), palette, rows).into_any_element()];
    body.extend(more);
    let mut footer = div().flex().justify_end().gap(px(space::SM));
    if !seen.is_empty() {
        footer = footer.child(clear_button(
            palette,
            page,
            &me.focus.clear_all,
            "all.clear",
        ));
    }
    let footer = footer.child(ui::button(
        palette,
        id("all.done"),
        "Done",
        Kind::Default,
        Some(&me.focus.close),
        true,
        close,
    ));
    let sheet = ui::Sheet {
        id: id("all"),
        scrim: id("all.scrim"),
        label: "All requests".into(),
        header: header.into_any_element(),
        body,
        scroll: place,
        footer: footer.into_any_element(),
    };
    debug_assert!(count >= MORE);
    Some(ui::sheet(palette, sheet, &me.focus.sheet, arrival, on_key))
}
