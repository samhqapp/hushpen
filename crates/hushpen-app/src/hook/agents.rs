//! Test hook for the Agents page: the `agents` state section and the actions that pick a part and
//! test it like the page does. The key and what a test heard are never in the state.
//! Compiled only with the `test-automation` feature.

use super::{register_action, set_state_section};
use crate::agents_page::{AgentsPage, Part};
use gpui_kit::{App, Entity};
use serde_json::Value;

pub fn attach(cx: &mut App, page: Entity<AgentsPage>) {
    set_state_section(cx, "agents", {
        let page = page.clone();
        move |cx| page.read(cx).state_json()
    });
    let _ = register_action(
        cx,
        "agents-test",
        "Pick a part on the Agents page and press Test. Args: {\"part\": \"transcribe\"}. A part \
         that is off is picked and not tested.",
        move |cx, args| {
            let key = args.get("part").and_then(Value::as_str).unwrap_or("");
            let part = Part::ALL.into_iter().find(|part| part.key() == key);
            let part = part.ok_or("needs args like {\"part\": \"transcribe\"}")?;
            page.update(cx, |page, cx| {
                page.pick(part, cx);
                page.test(cx);
            });
            Ok(Value::Null)
        },
    );
}
