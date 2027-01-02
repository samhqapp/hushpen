//! The grouped section: its frame, the lines between its rows, the title above it, and the help
//! line under it.

use super::scope::is_roomy;
use super::secondary;
use crate::motion;
use crate::theme::{
    self, BODY, HEADING, HELP, Palette, StyledType, TOOLBAR_TITLE, radius, size, space,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AbsoluteLength, AnyElement, App, BoxShadow, Div, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Transformation, div,
    point, px, radians, svg,
};

/// A section with a stroke and a soft fill. `rows` go in as they are; a line is drawn between
/// each two of them.
pub fn group(
    id: SharedString,
    palette: Palette,
    rows: Vec<AnyElement>,
) -> impl IntoElement + InteractiveElement {
    let mut group = group_frame(id, palette);
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            group = group.child(line(palette));
        }
        group = group.child(row);
    }
    group
}

/// The frame of a group with no rows yet, for a view that draws its rows itself.
pub fn group_frame(
    id: SharedString,
    palette: Palette,
) -> impl IntoElement + ParentElement + Styled + InteractiveElement {
    let group = div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .flex()
        .flex_col()
        .w_full()
        .overflow_hidden()
        .bg(palette.group)
        .rounded(px(radius::GROUP))
        .border_1();
    let mut group = edged(group, palette);
    let stroke = Some(AbsoluteLength::from(px(space::HAIRLINE)));
    let widths = &mut group.style().border_widths;
    (widths.top, widths.right, widths.bottom, widths.left) = (stroke, stroke, stroke, stroke);
    group
}

/// The color of the stroke of a card, and the thin light along its top in a look that has one.
pub fn edged<T: Styled>(card: T, palette: Palette) -> T {
    let card = card.border_color(palette.card_edge);
    let Some(light) = palette.card_top else {
        return card;
    };
    // Inside the card, so the light follows its round corners.
    card.shadow(vec![BoxShadow {
        color: light.into(),
        offset: point(px(0.0), px(1.0)),
        blur_radius: px(0.0),
        spread_radius: px(0.0),
        inset: true,
    }])
}

/// The room under the last row of a card, so its control ends as far from the bottom edge of the
/// card as from the side.
pub const CARD_END: f32 = size::ROW_PADDING - (size::CARD_ROW_HEIGHT - size::BUTTON_HEIGHT) / 2.0;

/// The head of a card: its title, a few muted words under it, and at most one control or value
/// at the right. It goes first in a [`group_frame`].
pub fn card_head(
    palette: Palette,
    heading_id: SharedString,
    title: impl Into<SharedString>,
    about: impl Into<SharedString>,
    trailing: Option<AnyElement>,
) -> impl IntoElement {
    let title = title.into();
    div()
        .flex()
        .items_start()
        .gap(px(space::MD))
        .w_full()
        .flex_none()
        .px(px(size::ROW_PADDING))
        .pt(px(size::CARD_GAP))
        .pb(px(space::MD))
        .child(
            super::text_column()
                .gap(px(space::XS))
                .child(
                    div()
                        .id(heading_id)
                        .test_support()
                        .role(Role::Heading)
                        .aria_label(title.clone())
                        .text_token(TOOLBAR_TITLE)
                        .text_color(palette.label)
                        .truncate_tight()
                        .child(title),
                )
                .child(
                    super::title(palette)
                        .text_color(palette.label_secondary)
                        .child(about.into()),
                ),
        )
        .children(trailing)
}

/// A card with a short title over its rows, and an optional line of help under them. The title
/// takes `<id>.heading` and the help `<id>.help`.
pub fn card(
    id: SharedString,
    palette: Palette,
    title: impl Into<SharedString>,
    rows: Vec<AnyElement>,
    help: Option<String>,
) -> AnyElement {
    let title = title.into();
    let part = |name: &str| SharedString::from(format!("{id}.{name}"));
    let heading = div()
        .id(part("heading"))
        .test_support()
        .role(Role::Heading)
        .aria_label(title.clone())
        .flex_none()
        .px(px(size::ROW_PADDING))
        .pt(px(size::CARD_GAP))
        .pb(px(space::XS + space::XXS))
        .text_token(TOOLBAR_TITLE)
        .text_color(palette.label)
        .child(title);
    let help = help.map(|text| {
        // The padding is on a box of its own, so the help measures as high as its lines.
        let line = div()
            .id(part("help"))
            .test_support()
            .aria_label(text.clone())
            .text_token(HELP)
            .text_color(palette.label_secondary)
            .child(text);
        div()
            .flex_none()
            .px(px(size::ROW_PADDING))
            .pb(px(space::MD))
            .child(line)
    });
    let mut card = group_frame(id, palette)
        .pb(px(space::XS + space::XXS))
        .child(heading);
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            card = card.child(line(palette));
        }
        card = card.child(row);
    }
    card.children(help).into_any_element()
}

/// Two columns of cards, or one column in the order of the numbers where the page is narrow.
pub fn columns(
    wide: bool,
    left: Vec<(usize, AnyElement)>,
    right: Vec<(usize, AnyElement)>,
) -> AnyElement {
    let column = |cards: Vec<(usize, AnyElement)>| {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(size::CARD_GAP))
            .children(cards.into_iter().map(|(_, card)| card))
    };
    if wide {
        return div()
            .flex()
            .items_start()
            .gap(px(size::CARD_GAP))
            .w_full()
            .child(column(left))
            .child(column(right))
            .into_any_element();
    }
    let mut cards = left;
    cards.extend(right);
    cards.sort_by_key(|(order, _)| *order);
    div()
        .flex()
        .w_full()
        .child(column(cards))
        .into_any_element()
}

/// The rows of a card that few people change, folded under one row that opens them.
pub fn fold(
    palette: Palette,
    id: SharedString,
    label: &'static str,
    open: bool,
    focus: &FocusHandle,
    rows: Vec<AnyElement>,
    toggle: impl Fn(&mut App) + 'static,
) -> AnyElement {
    /// More than a row with its help takes, so no row is cut while the fold is open.
    const ROW_ROOM: f32 = 72.0;
    let height = if is_roomy() {
        size::SETTING_ROW_HEIGHT
    } else {
        size::CARD_ROW_HEIGHT
    };
    let part = |name: &str| SharedString::from(format!("{id}.{name}"));
    let (toggle_id, focus) = (part("toggle"), focus.clone());
    motion::moving(part("motion"), f32::from(open), motion::CALM, move |at| {
        let fill = super::row_fill(&toggle_id, palette, Some(&focus));
        let header = div()
            .id(toggle_id)
            .relative()
            .child(fill)
            .test_support()
            .role(Role::Button)
            .aria_label(label)
            .aria_expanded(open)
            .track_focus(&focus)
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .w_full()
            .min_h(px(height))
            .px(px(size::ROW_PADDING))
            .cursor_pointer()
            .text_token(BODY)
            .text_color(palette.label_secondary)
            .child(label)
            .child(
                svg()
                    .path(IconName::ChevronRight.path())
                    .with_transformation(Transformation::rotate(radians(
                        at * std::f32::consts::FRAC_PI_2,
                    )))
                    .size(px(size::GLYPH))
                    .text_color(palette.label_tertiary),
            )
            .on_click(move |_, _, cx| toggle(cx));
        let fold = div().flex().flex_col().w_full().flex_none().child(header);
        if at == 0.0 {
            return fold;
        }
        let room = rows.len() as f32 * ROW_ROOM;
        let mut content = div().id(id).flex().flex_col().w_full().flex_none();
        for row in rows {
            content = content.child(line(palette)).child(row);
        }
        fold.child(if at == 1.0 {
            content
        } else {
            content.max_h(px(room * at)).overflow_hidden().opacity(at)
        })
    })
    .into_any_element()
}

/// The line between two rows of a group. It is as wide as the text and the controls of the rows.
pub fn line(palette: Palette) -> Div {
    div()
        .mx(px(size::ROW_PADDING))
        .flex_none()
        .h(theme::hairline())
        .bg(palette.line)
}

/// The title above a group, like a group title in System Settings: one line in the heading type
/// and the secondary label color, lined up with the text of the rows.
pub fn heading(palette: Palette, id: SharedString, text: &'static str) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Heading)
        .aria_label(text)
        .px(px(size::ROW_PADDING))
        .text_token(HEADING)
        .text_color(palette.label_secondary)
        .truncate()
        .child(text)
}

/// One section of a long page such as Settings or Models: the heading, the group, and the
/// optional help line under it.
pub fn titled_section(
    palette: Palette,
    heading_id: SharedString,
    title: &'static str,
    group: impl IntoElement,
    footer: Option<(SharedString, String)>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS + space::XXS))
        .w_full()
        .child(heading(palette, heading_id, title))
        .child(section(palette, group, footer))
        .into_any_element()
}

/// The Advanced rows at the bottom of a page: a title with a chevron that opens and folds them.
/// A search shows such rows without the fold.
pub fn advanced(
    palette: Palette,
    id: SharedString,
    open: bool,
    focus: &FocusHandle,
    rows: Vec<AnyElement>,
    toggle: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let part = |name: &str| SharedString::from(format!("{id}.{name}"));
    let (toggle_id, heading_id) = (part("toggle"), part("heading"));
    let focus = focus.clone();
    motion::moving(part("motion"), f32::from(open), motion::BASE, move |at| {
        let header = div()
            .id(toggle_id)
            .test_support()
            .role(Role::Button)
            .aria_label("Advanced")
            .aria_expanded(open)
            .track_focus(&focus)
            .flex()
            .items_center()
            .rounded(px(radius::BUTTON))
            .cursor_pointer()
            .focus_visible(move |style| style.bg(palette.hover()))
            .child(heading(palette, heading_id, "Advanced"))
            .child(
                svg()
                    .path(IconName::ChevronRight.path())
                    .with_transformation(Transformation::rotate(radians(
                        at * std::f32::consts::FRAC_PI_2,
                    )))
                    .size(px(size::NAV_ICON * 0.7))
                    .text_color(palette.label_tertiary),
            )
            .on_click(move |_, _, cx| toggle(cx));
        let section = div()
            .flex()
            .flex_col()
            .gap(px((space::XS + space::XXS) * at))
            .w_full()
            .child(header);
        if at == 0.0 {
            return section;
        }
        let height = rows.len() as f32 * size::ROW_MIN_HEIGHT;
        let content = group(id, palette, rows);
        if at == 1.0 {
            return section.child(content);
        }
        section.child(
            div()
                .max_h(px(height * at))
                .overflow_hidden()
                .opacity(at)
                .child(content),
        )
    })
    .into_any_element()
}

/// A group with the one line of help under it. The help is secondary text, cut to one line.
pub fn section(
    palette: Palette,
    group: impl IntoElement,
    footer: Option<(SharedString, String)>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .w_full()
        .child(group)
        .children(footer.map(|(id, text)| {
            secondary(palette)
                .id(id)
                .test_support()
                .px(px(size::ROW_PADDING))
                .child(text)
        }))
}
