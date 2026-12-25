//! Test hook for the voices the user makes: the `voices` state section and the actions that work
//! its sheet like the pointer and the keyboard do.
//! Compiled only with the `test-automation` feature.

use super::{register_action, set_state_section};
use crate::voices::{Page, VoiceLibrary};
use gpui_kit::{App, Context, Entity};
use serde_json::{Value, json};

type Run = fn(&mut VoiceLibrary, &str, &mut Context<VoiceLibrary>) -> Result<(), String>;

/// Each action takes one text, `value`, which some do not need.
const ACTIONS: [(&str, &str, Run); 10] = [
    (
        "voices-open",
        "Open the voices sheet like Clone a Voice or Manage Voices. Args: {\"value\": \"add\"} \
         turns to the page that makes a voice.",
        |me, page, cx| {
            me.open(None, cx);
            if page == "add" {
                me.turn_to(Page::Add, cx);
            }
            Ok(())
        },
    ),
    ("voices-close", "Close the voices sheet.", |me, _, cx| {
        me.dismiss(cx);
        Ok(())
    }),
    (
        "voices-record",
        "Press Record, or Stop while it records.",
        |me, _, cx| {
            me.toggle_take(cx);
            Ok(())
        },
    ),
    (
        "voices-file",
        "Use an audio file as the recording. Args: {\"value\": \"/path/clip.wav\"}.",
        |me, path, cx| {
            me.load_file(path.into(), cx);
            Ok(())
        },
    ),
    (
        "voices-words",
        "Type the words in the recording. Args: {\"value\": \"The bus was late.\"}.",
        |me, words, cx| {
            me.set_words(words.to_owned(), cx);
            Ok(())
        },
    ),
    (
        "voices-language",
        "Pick the language of the recording. Args: {\"value\": \"fr\"}.",
        |me, code, cx| {
            me.set_language(code, cx);
            Ok(())
        },
    ),
    (
        "voices-name",
        "Type the name of the voice. Args: {\"value\": \"Anna\"}.",
        |me, name, cx| {
            me.set_name(name.to_owned(), cx);
            Ok(())
        },
    ),
    ("voices-save", "Press Create Voice.", |me, _, cx| {
        me.save(cx)
    }),
    (
        "voices-use",
        "Press Use on a voice. Args: {\"value\": \"<id>\"}, an id of `voices.voices`.",
        |me, id, cx| me.choose(id, cx),
    ),
    (
        "voices-delete",
        "Delete a voice with its recording. Args: {\"value\": \"<id>\"}.",
        |me, id, cx| me.delete(id, cx),
    ),
];

pub fn attach(cx: &mut App, voices: Entity<VoiceLibrary>) {
    set_state_section(cx, "voices", {
        let voices = voices.clone();
        move |cx| voices.read(cx).state_json(cx)
    });
    for (name, help, run) in ACTIONS {
        let voices = voices.clone();
        let _ = register_action(cx, name, help, move |cx, args| {
            let value = args.get("value").and_then(Value::as_str);
            let value = value.unwrap_or_default().to_owned();
            voices.update(cx, |me, cx| run(me, &value, cx))?;
            Ok(json!({"value": value}))
        });
    }
}
