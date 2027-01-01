//! A list of rows a person can press, such as the pages of Settings or the cleanup profiles. The
//! row under the pointer fills over its whole width, and the lines next to it fade, so the fill
//! never sits on a line.

use crate::motion;
use crate::theme::{self, BODY, Palette, StyledType, radius, size, space};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div, px,
};

type Press = Box<dyn Fn(&mut Window, &mut App)>;

/// One row of a [`list`].
pub struct ListRow {
    pub id: SharedString,
    /// The name of the row for screen readers.
    pub label: SharedString,
    pub focus: FocusHandle,
    /// Whether the row is the chosen one, in a list that picks one of its rows.
    pub picked: Option<bool>,
    pub content: AnyElement,
    pub press: Press,
}

/// The rows of a card, with the lines between them.
pub fn list(palette: Palette, rows: Vec<ListRow>) -> impl IntoElement {
    List { palette, rows }
}

#[derive(IntoElement)]
struct List {
    palette: Palette,
    rows: Vec<ListRow>,
}

impl RenderOnce for List {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = self.palette;
        let mut list = div().flex().flex_col().w_full().flex_none();
        let mut above = None;
        for row in self.rows {
            let (at, follow) = motion::pointed(&row.id, Some(&row.focus), motion::FAST, window, cx);
            if let Some(above) = above {
                list = list.child(super::line(palette).opacity(1.0 - at.max(above)));
            }
            above = Some(at);
            list = list.child(draw(palette, row, at).on_hover(follow));
        }
        list
    }
}

fn draw(
    palette: Palette,
    row: ListRow,
    at: f32,
) -> impl StatefulInteractiveElement + IntoElement + use<> {
    /// How far the fill reaches past the text and the controls of the row.
    const REACH: f32 = space::SM;
    let ListRow {
        id,
        label,
        focus,
        picked,
        content,
        press,
    } = row;
    let fill = div()
        .id(SharedString::from(format!("{id}.fill")))
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(size::ROW_PADDING - REACH))
        .right(px(size::ROW_PADDING - REACH))
        .rounded(px(radius::SELECTION))
        .active(move |style| style.bg(palette.selection));
    let element = div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .gap(px(space::SM + space::XXS))
        .w_full()
        .flex_none()
        .min_h(px(size::CARD_ROW_HEIGHT))
        .px(px(size::ROW_PADDING))
        .text_token(BODY)
        .text_color(palette.label)
        .child(if at > 0.0 {
            fill.bg(theme::faded(palette.hover(), at))
        } else {
            fill
        })
        .test_support()
        .aria_label(label)
        .track_focus(&focus)
        .cursor_pointer()
        .on_click(move |_: &ClickEvent, window, cx| press(window, cx))
        .child(content);
    match picked {
        Some(picked) => element.role(Role::RadioButton).aria_toggled(if picked {
            Toggled::True
        } else {
            Toggled::False
        }),
        None => element.role(Role::Button),
    }
}
