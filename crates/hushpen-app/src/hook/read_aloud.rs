//! Test hook for Talk back and the Read aloud page of Settings: the `read` state section and the
//! actions that set the text, the voice and its blend, and play, pause, move, preview, stop, or
//! export like the view's controls do.
//! Compiled only with the `test-automation` feature.

use super::{register_action, set_state_section};
use crate::read_aloud::ReadAloud;
use gpui_kit::{App, Entity};
use hushpen_speech::TextFormat;
use serde_json::{Value, json};

fn text_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("needs args like {{\"{key}\": \"...\"}}"))
}

pub fn attach(cx: &mut App, read: Entity<ReadAloud>) {
    set_state_section(cx, "read", {
        let read = read.clone();
        move |cx| read.read(cx).state_json(cx)
    });
    let _ = register_action(
        cx,
        "read-text",
        "Put text in the text area like typing. Args: {\"text\": \"Hello\"}.",
        {
            let read = read.clone();
            move |cx, args| {
                let text = text_arg(&args, "text")?.to_owned();
                read.update(cx, |read, cx| read.set_text(&text, TextFormat::Plain, cx));
                Ok(json!({"chars": text.chars().count()}))
            }
        },
    );
    let _ = register_action(
        cx,
        "read-model",
        "Pick the voice model. Args: {\"model\": \"phonon\"}, or \"kokoro\" or \"neutts\".",
        {
            let read = read.clone();
            move |cx, args| {
                let model = text_arg(&args, "model")?.to_owned();
                read.update(cx, |read, cx| read.set_model(&model, cx))?;
                Ok(json!({"model": model}))
            }
        },
    );
    let _ = register_action(
        cx,
        "read-voice",
        "Pick a voice of the voice model by id. Args: {\"id\": \"af_heart\"}. The ids are in \
         `hookctl state` section `read.voices`.",
        {
            let read = read.clone();
            move |cx, args| {
                let id = text_arg(&args, "id")?.to_owned();
                read.update(cx, |read, cx| read.set_voice(&id, cx))?;
                Ok(json!({"id": id}))
            }
        },
    );
    let _ = register_action(
        cx,
        "read-blend",
        "Set the blend like Add Voice, the Blend with menus, and the Weight sliders. Args: \
         {\"voices\": [[\"am_adam\", 30], [\"bf_emma\", 20]], \"weight\": 50}: up to 3 voices \
         besides the chosen one, each weight 5 to 100; `weight` is the chosen voice's. An empty \
         list ends the blend.",
        {
            let read = read.clone();
            move |cx, args| {
                let voices = args
                    .get("voices")
                    .and_then(Value::as_array)
                    .ok_or("needs args like {\"voices\": [[\"am_adam\", 30]]}")?;
                let mut wanted = Vec::new();
                for each in voices {
                    let id = each.get(0).and_then(Value::as_str);
                    let weight = each.get(1).and_then(Value::as_f64);
                    let (Some(id), Some(weight)) = (id, weight) else {
                        return Err("each voice is [\"am_adam\", 30]".into());
                    };
                    wanted.push((id.to_owned(), weight as f32));
                }
                let weight = args.get("weight").and_then(Value::as_f64);
                read.update(cx, |read, cx| -> Result<(), String> {
                    while !read.blend().is_empty() {
                        read.remove_blend_voice(0, cx)?;
                    }
                    for (index, (id, weight)) in wanted.iter().enumerate() {
                        read.add_blend_voice(cx)?;
                        read.set_blend_voice(index, id, cx)?;
                        read.set_weight(Some(index), *weight, cx)?;
                    }
                    weight.map_or(Ok(()), |weight| read.set_weight(None, weight as f32, cx))
                })?;
                let view = read.read(cx);
                Ok(json!({"spoken_voice": view.spoken_voice(), "weight": view.weight()}))
            }
        },
    );
    let _ = register_action(
        cx,
        "read-speed",
        "Set the speed like the slider. Args: {\"speed\": 1.25}, from 0.5 to 2.",
        {
            let read = read.clone();
            move |cx, args| {
                let speed = args
                    .get("speed")
                    .and_then(Value::as_f64)
                    .ok_or("needs args like {\"speed\": 1.25}")?;
                read.update(cx, |read, cx| read.set_speed(speed as f32, cx))?;
                Ok(json!({"speed": read.read(cx).speed()}))
            }
        },
    );
    let _ = register_action(cx, "read-play", "Press Play.", {
        let read = read.clone();
        move |cx, _| {
            read.update(cx, |read, cx| read.play(cx))?;
            Ok(Value::Null)
        }
    });
    let _ = register_action(
        cx,
        "read-toggle",
        "Press the round Play or Pause button.",
        {
            let read = read.clone();
            move |cx, _| {
                read.update(cx, |read, cx| read.toggle(cx))?;
                Ok(Value::Null)
            }
        },
    );
    let _ = register_action(
        cx,
        "read-seek",
        "Go to a place in the read like the time line. Args: {\"ms\": 1500}.",
        {
            let read = read.clone();
            move |cx, args| {
                let ms = args.get("ms").and_then(Value::as_u64);
                let ms = ms.ok_or("needs args like {\"ms\": 1500}")?;
                read.update(cx, |read, cx| read.seek(ms, cx));
                Ok(json!({"ms": read.read(cx).timeline().position}))
            }
        },
    );
    let _ = register_action(
        cx,
        "read-preview",
        "Press Preview, or Stop while a Preview plays.",
        {
            let read = read.clone();
            move |cx, _| {
                read.update(cx, |read, cx| read.preview(cx))?;
                Ok(Value::Null)
            }
        },
    );
    let _ = register_action(
        cx,
        "read-recent",
        "Go on with an earlier text. Args: {\"id\": \"01J...\"}, from `hookctl state` section \
         `read.recents`.",
        {
            let read = read.clone();
            move |cx, args| {
                let id = text_arg(&args, "id")?.to_owned();
                read.update(cx, |read, cx| read.go_on_with(&id, cx))?;
                Ok(json!({"id": id}))
            }
        },
    );
    let _ = register_action(cx, "read-stop", "Press Stop.", {
        let read = read.clone();
        move |cx, _| {
            read.update(cx, |read, cx| read.stop(cx));
            Ok(Value::Null)
        }
    });
    let _ = register_action(
        cx,
        "read-export",
        "Press Save Audio. The save dialog answer comes from the dialog answer of the test \
         hook.",
        move |cx, _| {
            read.update(cx, |read, cx| read.export(cx))?;
            Ok(Value::Null)
        },
    );
}
