//! Test hook for the notes and the meetings: the `notes` and `meetings` state sections. They
//! hold counts and states, never words or titles. Compiled only with the `test-automation`
//! feature.

use super::set_state_section;
use crate::meetings::Meetings;
use crate::notes::Notes;
use gpui_kit::{App, Entity};

pub fn attach(cx: &mut App, notes: Entity<Notes>, meetings: Entity<Meetings>) {
    set_state_section(cx, "notes", move |cx| notes.read(cx).state_json());
    set_state_section(cx, "meetings", move |cx| meetings.read(cx).state_json());
}
