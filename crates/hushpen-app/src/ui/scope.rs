//! What a card gives to all rows and controls built for it: the room of the Settings rows
//! ([`roomy`]), and one width for the menus and buttons that stand under or beside each other
//! ([`same_width`]). A page builds its rows in a closure, and the rows and the controls read the
//! scope while they are built, so no row builder has to pass it on.

use crate::theme::size;
use gpui_kit::{
    App, Div, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled, Window, div, px,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Default)]
struct Scope {
    roomy: bool,
    widths: Option<Widths>,
    short: bool,
}

thread_local! {
    static SCOPE: RefCell<Scope> = RefCell::default();
}

/// Runs `build` with the scope `change` makes, and puts the old one back, also after a panic.
fn within<T>(change: impl FnOnce(&mut Scope), build: impl FnOnce() -> T) -> T {
    struct Back(Scope);
    impl Drop for Back {
        fn drop(&mut self) {
            SCOPE.set(std::mem::take(&mut self.0));
        }
    }
    let _back = Back(SCOPE.with_borrow(Scope::clone));
    SCOPE.with_borrow_mut(change);
    build()
}

/// The rows `build` makes are the ones of a Settings page: at least 62 px high, with one short
/// line of help in its own type.
pub fn roomy<T>(build: impl FnOnce() -> T) -> T {
    within(|scope| scope.roomy = true, build)
}

/// The sliders `build` makes are shorter, so a narrow card has room for their names.
pub fn short_sliders<T>(build: impl FnOnce() -> T) -> T {
    within(|scope| scope.short = true, build)
}

pub(super) fn slider_width() -> f32 {
    if SCOPE.with_borrow(|scope| scope.short) {
        size::SLIDER_SHORT_WIDTH
    } else {
        size::SLIDER_WIDTH
    }
}

pub(super) fn is_roomy() -> bool {
    SCOPE.with_borrow(|scope| scope.roomy)
}

/// The menus and the buttons `build` makes are all as wide as the widest of them, and at most
/// `most` pixels where that is set.
pub fn same_width<T>(most: Option<f32>, build: impl FnOnce() -> T) -> T {
    let widths = Widths(Rc::new(Shared {
        most: most.map_or(size::POP_UP_MAX_WIDTH, |most| {
            most.min(size::POP_UP_MAX_WIDTH)
        }),
        faces: RefCell::default(),
    }));
    within(|scope| scope.widths = Some(widths), build)
}

/// The menus and the buttons `build` makes keep their own widths inside a [`same_width`].
pub fn own_width<T>(build: impl FnOnce() -> T) -> T {
    within(|scope| scope.widths = None, build)
}

/// The controls of one card that share a width.
#[derive(Clone)]
pub(super) struct Widths(Rc<Shared>);

struct Shared {
    most: f32,
    /// What each control shows: its label, and the room its icon takes.
    faces: RefCell<Vec<(SharedString, f32)>>,
}

impl Widths {
    /// The set of the card that is being built.
    pub(super) fn here() -> Option<Self> {
        SCOPE.with_borrow(|scope| scope.widths.clone())
    }

    pub(super) fn most(&self) -> f32 {
        self.0.most
    }

    /// `face`, the content of a control, as wide as the widest content of the set. `extra` is the
    /// room its icon takes beside `label`, and `inset` what its padding is smaller than usual.
    ///
    /// All labels of the set are laid out under it with no height and no ink, so the layout itself
    /// finds the widest one. They are read at layout, when every control has joined the set.
    pub(super) fn join(&self, label: SharedString, extra: f32, inset: f32, face: Div) -> Div {
        let own = (label, extra - inset);
        let mut faces = self.0.faces.borrow_mut();
        // The rows of a list have the same buttons, so each label counts once.
        if !faces.contains(&own) {
            faces.push(own);
        }
        div()
            .flex()
            .flex_col()
            .flex_grow_1()
            .min_w_0()
            .child(face)
            .child(Labels {
                shared: Rc::clone(&self.0),
                inset,
            })
    }
}

/// The labels of a set, for their widths only.
#[derive(IntoElement)]
struct Labels {
    shared: Rc<Shared>,
    inset: f32,
}

impl RenderOnce for Labels {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let labels = self.shared.faces.borrow();
        div()
            .flex()
            .flex_col()
            .items_start()
            .h_0()
            .invisible()
            .children(labels.iter().map(|(label, extra)| {
                div()
                    .flex_none()
                    .h_0()
                    .whitespace_nowrap()
                    .pr(px(extra + self.inset))
                    .child(label.clone())
            }))
    }
}
