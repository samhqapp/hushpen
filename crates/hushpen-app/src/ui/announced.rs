//! Says in the accessibility tree that a control is off. gpui has no `aria_disabled`, so this
//! wraps the element and marks its node, which Windows, macOS, and Linux screen readers read.

use gpui_kit::gpui::{InspectorElementId, accesskit};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId,
    ParentElement, Pixels, StyleRefinement, Styled, Window,
};
use std::panic::Location;

/// `element`, announced as disabled while `disabled`.
pub(crate) fn announced<E: Element>(element: E, disabled: bool) -> Announced<E> {
    Announced { element, disabled }
}

pub(crate) struct Announced<E> {
    pub(super) element: E,
    disabled: bool,
}

impl<E: Element> IntoElement for Announced<E> {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl<E: Element + Styled> Styled for Announced<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl<E: Element + ParentElement> ParentElement for Announced<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element.extend(elements)
    }
}

impl<E: Element> Element for Announced<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.element.id()
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        self.element.source_location()
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.element.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.element
            .prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element
            .paint(id, inspector, bounds, layout, prepaint, window, cx)
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        self.element.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.element.write_a11y_info(node);
        if self.disabled {
            node.set_disabled();
        }
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut gpui_kit::gpui::A11ySubtreeBuilder,
    ) {
        self.element.a11y_synthetic_children(prepaint, builder)
    }
}

#[cfg(test)]
mod tests {
    use crate::theme::{self, Palette};
    use crate::ui::{self, Kind};
    use gpui_kit::gpui::accesskit;
    use gpui_kit::{Element, IntoElement, TestAppContext};

    /// What a screen reader would read: the node of `element` as gpui writes it.
    fn node<E: IntoElement>(element: E) -> accesskit::Node {
        let element = element.into_element();
        let mut node = accesskit::Node::new(element.a11y_role().expect("a role"));
        element.write_a11y_info(&mut node);
        node
    }

    fn palette(cx: &mut TestAppContext) -> Palette {
        cx.update(gpui_kit::init);
        cx.update(theme::install);
        cx.read(theme::palette)
    }

    #[gpui_kit::test]
    fn a_gray_button_and_switch_are_announced_as_disabled(cx: &mut TestAppContext) {
        let palette = palette(cx);
        let focus = cx.update(|cx| cx.focus_handle());
        for enabled in [false, true] {
            let button = ui::button(
                palette,
                "button".into(),
                "Go",
                Kind::Plain,
                Some(&focus),
                enabled,
                |_, _| {},
            );
            assert_eq!(node(button).is_disabled(), !enabled);
            let switch = ui::switch_frame(palette, "switch".into(), "Sound", true, enabled, &focus);
            assert_eq!(node(switch).is_disabled(), !enabled);
        }
    }
}
