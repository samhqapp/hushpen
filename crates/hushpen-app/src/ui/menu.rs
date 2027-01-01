//! Pop-up buttons and their menus. An open menu floats above the page under its button, so no
//! group cuts it, and it shows whole options only, scrolling past the eighth. A choice, Esc, or
//! a press outside closes it, and the button keeps the focus; Tab closes it on the way to the
//! next control. Up and Down move through the options.
//!
//! Long menus and menus that request search start with a focused search field. Typing filters
//! the options, Up and Down walk the ones left, and Enter picks the first. Esc clears the text
//! first and closes the menu the next time.

use super::controls::{menu_button, search_field};
use super::{secondary, title};
use crate::motion;
use crate::theme::{self, BODY, HELP, Palette, StyledType, radius, size, space};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::base::Popup;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, BoxShadow, ClickEvent, Div, Entity, FocusHandle,
    Focusable as _, InteractiveElement, IntoElement, KeyDownEvent, MouseDownEvent, ParentElement,
    Pixels, Point, RenderOnce, Rgba, Role, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Window, div, point, px, svg, transparent_black,
};
use std::rc::Rc;

/// The menu's shadow. A menu at a window edge keeps this room free, so no part of it is cut.
const SHADOW_BLUR: f32 = space::MD;
const SHADOW_DOWN: f32 = space::XS;
/// What gpui-base's `Popup` keeps between a button's menu and a window edge.
const POPUP_WINDOW_MARGIN: f32 = 8.0;

type Close = Rc<dyn Fn(&mut App)>;
type Choose = Rc<dyn Fn(&mut Window, &mut App)>;
type CustomQuery = Box<dyn Fn(String, &mut Window, &mut App)>;
type Keep = Rc<dyn Fn(&str) -> bool>;

/// How high the options of a menu are, and how many of them show before the list scrolls.
#[derive(Clone, Copy)]
struct Sizes {
    row: f32,
    gap: f32,
    padding: f32,
    shown: usize,
    /// The widest the menu gets.
    most: f32,
}

impl Sizes {
    const ONE_LINE: Self = Self {
        row: size::MENU_ROW_HEIGHT,
        gap: 0.0,
        padding: size::MENU_PADDING,
        shown: size::MENU_OPTIONS_SHOWN,
        most: size::MENU_MAX_WIDTH,
    };
    /// About as high as the usual menu at its highest.
    const TALL: Self = Self {
        row: size::MENU_TALL_ROW_HEIGHT,
        gap: size::MENU_TALL_ROW_GAP,
        padding: size::MENU_TALL_PADDING,
        shown: 4,
        most: size::MENU_TALL_MAX_WIDTH,
    };

    /// The height of `options` with the gaps between them.
    fn height(self, options: usize) -> f32 {
        let options = options as f32;
        options * self.row + (options - 1.0).max(0.0) * self.gap
    }
}

/// One option of a menu.
struct Choice {
    id: SharedString,
    label: String,
    detail: Option<String>,
    selected: bool,
    focus: FocusHandle,
    choose: Choose,
    /// The color of `detail`, such as green for a device that answers.
    tone: Option<Rgba>,
    /// A hairline under the option, which sets the next options apart.
    rule: bool,
    /// An etched badge at the right end, such as a voice's grade.
    badge: Option<&'static str>,
    /// Whether a search query keeps the option, in place of a match on its label.
    keep: Option<Keep>,
    /// The size at the right end, and the line under the label that says what the option can do.
    about: Option<(String, &'static str)>,
}

/// The open menu of a pop-up button: the list box `list` and its options. `close` runs after a
/// choice, on Esc, and on a press outside the menu.
pub struct Menu {
    actions: bool,
    list: SharedString,
    choices: Vec<Choice>,
    close: Close,
    always_searchable: bool,
    custom: Option<(FocusHandle, CustomQuery)>,
    /// The placeholder of the search field and the line of tokens under it.
    help: Option<(&'static str, &'static str)>,
}

impl Menu {
    pub fn new(list: SharedString, close: impl Fn(&mut App) + 'static) -> Self {
        Self {
            actions: false,
            list,
            choices: Vec::new(),
            close: Rc::new(close),
            always_searchable: false,
            custom: None,
            help: None,
        }
    }

    /// A compact action menu under a custom button.
    pub fn under(
        mut self,
        palette: Palette,
        id: SharedString,
        button: impl IntoElement,
        focus: &FocusHandle,
    ) -> AnyElement {
        self.actions = true;
        Host {
            palette,
            id,
            button: button.into_any_element(),
            focus: focus.clone(),
            menu: Some(self),
            fixed_width: None,
        }
        .into_any_element()
    }

    /// Pointer menus share the popup's outside press capture, keys, and surface.
    pub fn at(
        mut self,
        palette: Palette,
        position: Point<Pixels>,
        focus: &FocusHandle,
    ) -> AnyElement {
        self.actions = true;
        let scroll = ScrollHandle::new();
        let host = div()
            .id(SharedString::from(format!("{}.host", self.list)))
            .test_support()
            .track_focus(focus)
            .role(Role::Group)
            .on_key_down(keys(&self, focus, &scroll, None))
            .child(panel(palette, self, focus, &scroll, None, None).occlude());
        gpui_kit::deferred(
            gpui_kit::anchored()
                .position(position)
                .snap_to_window_with_margin(gpui_kit::Edges {
                    top: px(SHADOW_BLUR - SHADOW_DOWN),
                    right: px(SHADOW_BLUR),
                    bottom: px(SHADOW_BLUR + SHADOW_DOWN),
                    left: px(SHADOW_BLUR),
                })
                .child(host),
        )
        .into_any_element()
    }

    /// Keep search available even when the service lists few or no models.
    pub fn always_searchable(mut self) -> Self {
        self.always_searchable = true;
        self
    }

    /// Offer the typed value when the list has no match.
    pub fn custom_query(
        mut self,
        focus: &FocusHandle,
        choose: impl Fn(String, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.custom = Some((focus.clone(), Box::new(choose)));
        self
    }

    /// Adds the option `id`. The chosen one has a check before its label, and `detail` is a
    /// short secondary note after it.
    pub fn option(
        mut self,
        id: SharedString,
        label: impl Into<String>,
        detail: Option<String>,
        selected: bool,
        focus: &FocusHandle,
        choose: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.choices.push(Choice {
            id,
            label: label.into(),
            detail,
            selected,
            focus: focus.clone(),
            choose: Rc::new(choose),
            tone: None,
            rule: false,
            badge: None,
            keep: None,
            about: None,
        });
        self
    }

    /// Says what each option is for: its size, and one line on what it can do. The options are
    /// taller then, and the chosen one is blue.
    pub fn about(mut self, about: Vec<(String, &'static str)>) -> Self {
        for (choice, about) in self.choices.iter_mut().zip(about) {
            choice.about = Some(about);
        }
        self
    }

    fn sizes(&self) -> Sizes {
        if self.choices.iter().any(|choice| choice.about.is_some()) {
            Sizes::TALL
        } else {
            Sizes::ONE_LINE
        }
    }

    /// Colors the detail of the last option.
    pub fn tone(mut self, tone: Rgba) -> Self {
        if let Some(last) = self.choices.last_mut() {
            last.tone = Some(tone);
        }
        self
    }

    /// An etched badge at the right end of the last option.
    pub fn badge(mut self, badge: &'static str) -> Self {
        if let Some(last) = self.choices.last_mut() {
            last.badge = Some(badge);
        }
        self
    }

    /// Decides whether a query keeps the last option, in place of a match on its label.
    pub fn keep(mut self, keep: impl Fn(&str) -> bool + 'static) -> Self {
        if let Some(last) = self.choices.last_mut() {
            last.keep = Some(Rc::new(keep));
        }
        self
    }

    /// A search placeholder and a line under the field that lists what the query takes.
    pub fn search_help(mut self, placeholder: &'static str, hint: &'static str) -> Self {
        self.help = Some((placeholder, hint));
        self
    }

    /// Draws a hairline under the last option.
    pub fn separator(mut self) -> Self {
        if let Some(last) = self.choices.last_mut() {
            last.rule = true;
        }
        self
    }

    /// The chosen option, or the first when none is.
    fn chosen(&self) -> usize {
        self.choices
            .iter()
            .position(|each| each.selected)
            .unwrap_or(0)
    }

    fn searchable(&self) -> bool {
        self.always_searchable || self.custom.is_some() || self.choices.len() > self.sizes().shown
    }

    fn filtered(mut self, query: &str) -> Self {
        let query = query.trim();
        if query.is_empty() {
            return self;
        }
        let needle = query.to_lowercase();
        self.choices.retain(|each| {
            if let Some(keep) = &each.keep {
                return keep(query);
            }
            each.label.to_lowercase().contains(&needle)
                || (self.custom.is_some()
                    && each
                        .detail
                        .as_ref()
                        .is_some_and(|detail| detail.to_lowercase().contains(&needle)))
        });
        if self.choices.is_empty()
            && let Some((focus, choose)) = self.custom.take()
        {
            let id = SharedString::from(format!("{}.custom", self.list));
            let value = query.to_owned();
            return self.option(
                id,
                format!("Use \"{value}\""),
                None,
                false,
                &focus,
                move |window, cx| {
                    choose(value.clone(), window, cx);
                },
            );
        }
        self
    }
}

/// A pop-up button: the current value and a chevron, and its menu while it is open.
pub struct PopUp<'a> {
    /// The button. The element that holds the button and its menu is `<id>.popup`.
    pub id: SharedString,
    /// What the button picks; its accessible name is `<label>: <current>`.
    pub label: &'a str,
    pub current: String,
    pub enabled: bool,
    pub focus: &'a FocusHandle,
    /// The open menu, or `None` while it is closed.
    pub menu: Option<Menu>,
}

pub struct SizedPopUp<'a> {
    button: PopUp<'a>,
    width: Option<f32>,
    most: Option<f32>,
}

impl<'a> From<PopUp<'a>> for SizedPopUp<'a> {
    fn from(button: PopUp<'a>) -> Self {
        Self {
            button,
            width: None,
            most: None,
        }
    }
}

impl<'a> PopUp<'a> {
    /// Keep related controls aligned even as the selected labels change.
    pub fn width(self, width: f32) -> SizedPopUp<'a> {
        SizedPopUp {
            button: self,
            width: Some(width),
            most: None,
        }
    }

    /// Cuts the current value at `most` pixels, in a card with less room than a page. `None`
    /// keeps the usual limit.
    pub fn at_most(self, most: Option<f32>) -> SizedPopUp<'a> {
        SizedPopUp {
            button: self,
            width: None,
            most,
        }
    }
}

/// The pop-up button, with its menu under it while it is open. `toggle` runs on a press of the
/// button.
pub fn pop_up<'a>(
    palette: Palette,
    pop_up: impl Into<SizedPopUp<'a>>,
    toggle: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let SizedPopUp {
        button,
        width,
        most,
    } = pop_up.into();
    let PopUp {
        id,
        label,
        current,
        enabled,
        focus,
        menu,
    } = button;
    let mut button = menu_button(palette, id.clone(), label, current, enabled, focus, toggle);
    if let Some(most) = most {
        button = button.max_w(px(most.min(size::POP_UP_MAX_WIDTH)));
    }
    if let Some(width) = width {
        button = button.w(px(width)).max_w(px(width)).justify_between();
    }
    Host {
        palette,
        button: button.into_any_element(),
        fixed_width: width,
        id,
        focus: focus.clone(),
        menu,
    }
    .into_any_element()
}

/// The button and its menu. It keeps the scroll of the list from frame to frame.
#[derive(IntoElement)]
struct Host {
    palette: Palette,
    id: SharedString,
    button: AnyElement,
    fixed_width: Option<f32>,
    focus: FocusHandle,
    menu: Option<Menu>,
}

/// The scroll of the list, whether the menu was open in the last frame, and the search of a
/// long menu.
struct ListScroll {
    handle: ScrollHandle,
    open: bool,
    /// Built when the first long menu opens.
    search: Option<Entity<InputState>>,
    /// What the search field holds.
    query: String,
    /// The widest the list has been since the menu opened. The menu keeps it while a query
    /// leaves shorter options, so it does not shrink under the pointer.
    width: Pixels,
    /// Moves Tab out of the search field while a long menu is open.
    leave: Option<Subscription>,
}

impl ListScroll {
    /// The search field, built on first use. Its text drives the options that show.
    fn search_in(
        &mut self,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Entity<InputState> {
        if let Some(search) = &self.search {
            return search.clone();
        }
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        cx.subscribe_in(&search, window, |this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = input.read(cx).value().to_string();
                this.handle.set_offset(Point::default());
                cx.notify();
            }
        })
        .detach();
        self.search = Some(search.clone());
        search
    }
}

impl RenderOnce for Host {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            palette,
            id,
            button,
            fixed_width,
            focus,
            menu,
        } = self;
        let state =
            window.use_keyed_state(SharedString::from(format!("{id}.scroll")), cx, |_, _| {
                ListScroll {
                    handle: ScrollHandle::new(),
                    open: false,
                    search: None,
                    query: String::new(),
                    width: px(0.0),
                    leave: None,
                }
            });
        let (scroll, opening) = state.update(cx, |state, _| {
            let opening = menu.is_some() && !state.open;
            state.open = menu.is_some();
            if menu.is_none() {
                state.leave = None;
            }
            if opening {
                state.query.clear();
                state.width = px(0.0);
            } else if menu.is_some() {
                state.width = state.width.max(state.handle.bounds().size.width);
            }
            (state.handle.clone(), opening)
        });
        let host = Popup::new(SharedString::from(format!("{id}.popup")), button)
            .anchor(Anchor::TopRight)
            .offset(px(space::XS))
            .flex()
            .flex_none();
        let Some(mut menu) = menu else {
            return host;
        };
        let search = menu
            .searchable()
            .then(|| state.update(cx, |state, cx| state.search_in(window, cx)));
        let (query, width) = {
            let state = state.read(cx);
            (state.query.clone(), state.width)
        };
        if let Some(search) = &search
            && opening
        {
            let placeholder = menu.help.map_or("Search", |(placeholder, _)| placeholder);
            search.update(cx, |input, cx| {
                input.set_value("", window, cx);
                input.set_placeholder(placeholder, window, cx);
            });
            let field = search.read(cx).focus_handle(cx);
            window.defer(cx, {
                let field = field.clone();
                move |window, cx| window.focus(&field, cx)
            });
            // The search field is the last tab stop of the window, so Tab would wrap around to
            // the sidebar. The tab key goes before the action that moves the focus, to leave the
            // menu from its button, as from the other pop-ups.
            let (close, button) = (Rc::clone(&menu.close), focus.clone());
            let leave = cx.intercept_keystrokes(move |event, window, cx| {
                if event.keystroke.key != "tab" || !field.is_focused(window) {
                    return;
                }
                close(cx);
                window.focus(&button, cx);
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            });
            state.update(cx, |state, _| state.leave = Some(leave));
        }
        if search.is_some() {
            menu = menu.filtered(&query);
        }
        // The menu drops a few pixels into place as it fades in. Its place stays in the frame only
        // while it is open, so each opening plays once.
        let arrival = motion::enter(
            SharedString::from(format!("{id}.arrival")),
            motion::FAST,
            window,
            cx,
        );
        if opening {
            // A menu opens with its chosen option in view. The list has not been measured yet,
            // so the offset comes from the fixed option height.
            let sizes = menu.sizes();
            let hidden = (menu.chosen() + 1).saturating_sub(sizes.shown);
            let above = hidden as f32 * (sizes.row + sizes.gap);
            scroll.set_offset(point(px(0.0), -px(above)));
        }
        let inside = focus.is_focused(window)
            || search
                .as_ref()
                .is_some_and(|search| search.read(cx).focus_handle(cx).is_focused(window))
            || menu
                .choices
                .iter()
                .any(|each| each.focus.is_focused(window));
        if !inside && window.focused(cx).is_some() {
            // Tab and the other moves of the focus run as actions, before any key listener, so
            // the menu closes once the focus is somewhere else.
            let close = Rc::clone(&menu.close);
            window.defer(cx, move |_, cx| close(cx));
        }
        // The keys reach the host from the button and from the options, which draw later but
        // stay inside it for key dispatch.
        let search = search.map(|input| Search {
            input,
            state: state.clone(),
            width,
        });
        // A menu pushed up by the bottom edge keeps the room of its shadow: `Popup` keeps 8 pt
        // by itself, and the padding adds the rest.
        let keys = keys(&menu, &focus, &scroll, search.clone());
        let surface = div()
            .pb(px(SHADOW_BLUR + SHADOW_DOWN - POPUP_WINDOW_MARGIN))
            .child(panel(palette, menu, &focus, &scroll, search, fixed_width));
        host.on_key_down(keys)
            .content(motion::arrive(surface, arrival, -motion::NUDGE))
    }
}

/// The search field of a long menu, and the state that holds its text.
#[derive(Clone)]
struct Search {
    input: Entity<InputState>,
    state: Entity<ListScroll>,
    /// The width the list has had since the menu opened.
    width: Pixels,
}

impl Search {
    /// Empties the field. `set_value` sends no change event, so the query is set here too.
    fn clear(&self, window: &mut Window, cx: &mut App) {
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.state.update(cx, |state, cx| {
            state.query.clear();
            state.handle.set_offset(Point::default());
            cx.notify();
        });
    }

    fn focused(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }
}

/// Esc clears the search text, and closes the menu when there is none; Up and Down move through
/// the options, starting at the chosen one, and scroll the one they reach into view. Up from the
/// first option goes back to the search field, where Enter picks the first option left.
fn keys(
    menu: &Menu,
    button: &FocusHandle,
    scroll: &ScrollHandle,
    search: Option<Search>,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    let close = Rc::clone(&menu.close);
    let options: Vec<FocusHandle> = menu.choices.iter().map(|each| each.focus.clone()).collect();
    let first = menu.choices.first().map(|each| Rc::clone(&each.choose));
    let chosen = menu.chosen();
    let (button, scroll) = (button.clone(), scroll.clone());
    move |event, window, cx| match event.keystroke.key.as_str() {
        "escape" => {
            if let Some(search) = &search
                && !search.input.read(cx).value().is_empty()
            {
                search.clear(window, cx);
                search.input.update(cx, |input, cx| input.focus(window, cx));
            } else {
                close(cx);
                window.focus(&button, cx);
            }
            cx.stop_propagation();
        }
        "enter"
            if search
                .as_ref()
                .is_some_and(|search| search.focused(window, cx)) =>
        {
            if let Some(choose) = &first
                && search
                    .as_ref()
                    .is_some_and(|search| !search.input.read(cx).value().is_empty())
            {
                choose(window, cx);
                close(cx);
                window.focus(&button, cx);
            }
            cx.stop_propagation();
        }
        key @ ("down" | "up") => {
            let focused = options.iter().position(|each| each.is_focused(window));
            let next = match focused {
                None if key == "up" && search.is_some() => None,
                None => Some(chosen),
                Some(0) if key == "up" && search.is_some() => None,
                Some(at) if key == "down" => Some((at + 1).min(options.len().saturating_sub(1))),
                Some(at) => Some(at.saturating_sub(1)),
            };
            match (next, &search) {
                (Some(next), _) => {
                    if let Some(option) = options.get(next) {
                        window.focus(option, cx);
                        scroll.scroll_to_item(next);
                    }
                }
                (None, Some(search)) => {
                    search.input.update(cx, |input, cx| input.focus(window, cx))
                }
                (None, None) => {}
            }
            cx.stop_propagation();
        }
        _ => {}
    }
}

/// The floating surface: the search field of a long menu, then the options in a list box that
/// scrolls past `MENU_LIST_MAX_HEIGHT`.
fn panel(
    palette: Palette,
    menu: Menu,
    button: &FocusHandle,
    scroll: &ScrollHandle,
    search: Option<Search>,
    fixed_width: Option<f32>,
) -> Div {
    let sizes = menu.sizes();
    let Menu {
        actions,
        list,
        choices,
        close,
        help,
        ..
    } = menu;
    let outside = {
        let (close, button) = (Rc::clone(&close), button.clone());
        // Like a native menu, the press that closes it does not reach what is under it.
        move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            close(cx);
            window.focus(&button, cx);
            cx.stop_propagation();
        }
    };
    let mut rows: Vec<AnyElement> = Vec::new();
    for choice in choices {
        let rule = choice.rule;
        rows.push(option_row(palette, choice, &close, button, actions));
        if rule {
            // Half the hairline strength, as in a native menu.
            rows.push(
                div()
                    .flex_none()
                    .w_full()
                    .my(px(space::XS))
                    .px(px(space::SM))
                    .child(div().h(theme::hairline()).bg(palette.line).opacity(0.5))
                    .into_any_element(),
            );
        }
    }
    if rows.is_empty() {
        rows.push(no_matches(palette, &list));
    }
    let min_width = search.as_ref().map_or(size::MENU_MIN_WIDTH, |search| {
        let seen = f32::from(search.width) + 2.0 * size::MENU_PADDING + 1.0;
        seen.clamp(size::MENU_MIN_WIDTH, size::MENU_MAX_WIDTH)
    });
    let field = search.map(|search| {
        div()
            .w_full()
            .mb(px(space::XS))
            .child(search_field(
                palette,
                SharedString::from(format!("{list}.search")),
                "Search options",
                &search.input,
            ))
            .children(help.map(|(_, hint)| {
                secondary(palette)
                    .id(SharedString::from(format!("{list}.hint")))
                    .test_support()
                    .pt(px(space::XS))
                    .px(px(space::SM))
                    .child(hint)
            }))
    });
    div()
        .min_w(px(fixed_width.unwrap_or(min_width)))
        .max_w(px(fixed_width.unwrap_or(sizes.most)))
        .p(px(sizes.padding))
        .rounded(px(radius::MENU))
        .border(theme::hairline())
        .border_color(palette.menu_edge)
        .bg(if actions {
            Rgba {
                a: 1.0,
                ..palette.menu
            }
        } else {
            palette.menu
        })
        .shadow(vec![BoxShadow {
            color: palette.shadow.into(),
            offset: point(px(0.0), px(SHADOW_DOWN)),
            blur_radius: px(SHADOW_BLUR),
            spread_radius: px(0.0),
            inset: false,
        }])
        .on_mouse_down_out(outside)
        .children(field)
        .child(
            div()
                .id(list)
                .test_support()
                .role(Role::ListBox)
                .flex()
                .flex_col()
                .gap(px(sizes.gap))
                .max_h(px(sizes.height(sizes.shown)))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children(rows)
                .child(super::edge_fade(scroll, palette.menu)),
        )
}

/// An option with its size at the right end and a line under both on what it can do. The chosen
/// one has a soft blue fill in Light and the fill of a selected row in Dark.
fn tall_option(
    palette: Palette,
    option: impl Styled + ParentElement + IntoElement,
    check: impl IntoElement,
    label: String,
    (bytes, about): (String, &'static str),
    selected: bool,
) -> AnyElement {
    let palette = palette.in_row(selected);
    let muted = || {
        div()
            .text_token(HELP)
            .text_color(palette.label_secondary)
            .whitespace_nowrap()
    };
    let first = div()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .w_full()
        .child(title(palette).flex_1().min_w_0().child(label))
        .child(muted().flex_none().child(bytes));
    let mut option = option
        .h(px(size::MENU_TALL_ROW_HEIGHT))
        .px(px(size::MENU_TALL_ROW_PADDING))
        .gap(px(space::SM));
    if selected {
        option = option.bg(if palette.appearance.is_dark() {
            palette.selection
        } else {
            theme::faded(palette.accent, 0.1)
        });
    }
    option
        .child(check)
        .child(
            super::text_column()
                .child(first)
                .child(muted().truncate().child(about)),
        )
        .into_any_element()
}

/// The one disabled row of a menu whose search leaves no option. Its text lines up with the
/// labels of the options.
fn no_matches(palette: Palette, list: &SharedString) -> AnyElement {
    div()
        .id(SharedString::from(format!("{list}.empty")))
        .test_support()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(px(size::MENU_ROW_HEIGHT))
        .pl(px(space::SM + size::GLYPH + space::XS + space::XXS))
        .text_token(BODY)
        .text_color(palette.label_tertiary)
        .child("No matches")
        .into_any_element()
}

/// One option: the check, the label, and the note. Picking it closes the menu and gives the
/// focus back to the button.
fn option_row(
    palette: Palette,
    choice: Choice,
    close: &Close,
    button: &FocusHandle,
    actions: bool,
) -> AnyElement {
    let Choice {
        id,
        label,
        detail,
        selected,
        focus,
        choose,
        tone,
        rule: _,
        badge,
        keep: _,
        about,
    } = choice;
    let status_id = SharedString::from(format!("{id}.status"));
    let id_badge = format!("{id}.badge");
    let (close, button) = (Rc::clone(close), button.clone());
    let on_click = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        choose(window, cx);
        close(cx);
        window.focus(&button, cx);
    };
    let check = svg()
        .path(IconName::Check.path())
        .size(px(size::GLYPH))
        .flex_none()
        .text_color(if selected && about.is_some() {
            palette.accent_text
        } else if selected {
            palette.label
        } else {
            transparent_black().into()
        });
    let spoken = match &about {
        Some((bytes, line)) => format!("{label}, {bytes}. {line}"),
        None => label.clone(),
    };
    let element = div()
        .id(id)
        .test_support()
        .track_focus(&focus)
        .role(Role::ListBoxOption)
        .aria_label(spoken)
        .aria_selected(selected)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(space::XS + space::XXS))
        .w_full()
        .h(px(size::MENU_ROW_HEIGHT))
        .px(px(space::SM))
        .rounded(px(radius::BUTTON))
        .text_token(BODY)
        .text_color(palette.label)
        .cursor_pointer()
        .hover(move |style| style.bg(palette.hover()))
        .focus_visible(move |style| style.bg(palette.hover()))
        .on_click(on_click);
    let element = match about {
        Some(about) => return tall_option(palette, element, check, label, about, selected),
        None => element.children((!actions).then_some(check)),
    };
    let badge =
        badge.map(|word| crate::models::panel::etched_badge(palette, id_badge.into(), word));
    match (detail, tone) {
        // A toned detail is a reading, such as a ping: a status at the right end like a value.
        (Some(detail), Some(tone)) => element
            .child(title(palette).flex_none().max_w_full().child(label))
            .child(
                secondary(palette)
                    .id(status_id)
                    .test_support()
                    .role(Role::Status)
                    .flex_1()
                    .min_w_0()
                    .text_right()
                    .text_color(tone)
                    .child(detail),
            ),
        (Some(detail), None) => element
            .child(title(palette).flex_none().max_w_full().child(label))
            .child(secondary(palette).flex_1().min_w_0().child(detail)),
        (None, _) => element.child(title(palette).flex_1().min_w_0().child(label)),
    }
    .children(badge)
    .into_any_element()
}
