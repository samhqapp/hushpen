//! Test hook for sync of notes and history: the `sync` state section. It holds states and
//! counts, never the sync key. Compiled only with the `test-automation` feature.

use super::set_state_section;
use crate::sync::Sync;
use gpui_kit::{App, Entity};

pub fn attach(cx: &mut App, sync: Entity<Sync>) {
    set_state_section(cx, "sync", move |cx| sync.read(cx).state_json());
}
