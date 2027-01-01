//! The Manual view: the Transcribe tab, after Home in the title bar.

use super::Files;
use crate::hook;
use crate::import;
use gpui_kit::TestSupportExt as _;
use gpui_kit::{App, Entity, InteractiveElement, IntoElement, ParentElement, Styled, div};

pub fn render(files: &Entity<Files>, cx: &mut App) -> impl IntoElement + use<> {
    let import = files.read(cx).import().clone();
    div()
        .id(hook::id("files", "view"))
        .test_support()
        .flex()
        .flex_col()
        .child(import::panel::render(&import, cx))
}
