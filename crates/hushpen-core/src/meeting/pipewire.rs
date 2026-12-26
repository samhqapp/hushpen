//! What `pw-dump`, PipeWire's own tool, says about the running audio streams on Linux. The probe
//! reads who records, and the recording of a call reads which stream holds its sound.

use serde_json::Value;
use std::collections::HashMap;

/// One running stream of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stream {
    /// The file name of the program, such as `zoom`.
    pub binary: String,
    /// The process id the program gave. A sandboxed program gives the id inside its sandbox.
    pub pid: u32,
    /// The number PulseAudio clients know the stream by.
    pub serial: u32,
    /// It records from a microphone. Otherwise it plays.
    pub input: bool,
    /// The name of the output a playing stream goes to.
    pub sink: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub streams: Vec<Stream>,
    pub default_sink: Option<String>,
}

impl Graph {
    /// The one stream that plays the sound of a program, chosen by `of_program` from its process
    /// ids. `None` when it plays nothing, or more than one stream: then only the whole output is
    /// sure to hold the call.
    pub fn voice(&self, mut of_program: impl FnMut(u32) -> bool) -> Option<&Stream> {
        let mut playing = self
            .streams
            .iter()
            .filter(|stream| !stream.input && stream.sink.is_some() && of_program(stream.pid));
        let one = playing.next()?;
        playing.next().is_none().then_some(one)
    }
}

/// Reads the output of `pw-dump`, or `None` when it is something else.
pub fn read(dump: &[u8]) -> Option<Graph> {
    let objects: Vec<Value> = serde_json::from_slice(dump).ok()?;
    let kind = |object: &Value, kind: &str| {
        object["type"]
            .as_str()
            .is_some_and(|name| name.strip_prefix("PipeWire:Interface:") == Some(kind))
    };
    // PipeWire properties can be JSON numbers or decimal strings.
    let id = |value: &Value| value.as_u64().or_else(|| value.as_str()?.parse().ok());
    let mut graph = Graph::default();
    let mut configured_sink: Option<String> = None;
    let mut clients = HashMap::new();
    let mut sinks = HashMap::new();
    // A stream also links to whoever records it, such as this app, so all links are kept.
    let mut links = Vec::new();
    for object in &objects {
        let info = &object["info"];
        let props = &info["props"];
        if kind(object, "Client") {
            if let Some(client) = id(&object["id"]) {
                clients.insert(client, props);
            }
        } else if kind(object, "Link") {
            if info["state"].as_str().is_none_or(|state| state == "active")
                && let (Some(from), Some(to)) =
                    (id(&info["output-node-id"]), id(&info["input-node-id"]))
            {
                links.push((from, to));
            }
        } else if kind(object, "Node")
            && props["media.class"]
                .as_str()
                .is_some_and(|class| class.starts_with("Audio/Sink"))
            && let (Some(node), Some(name)) = (id(&object["id"]), props["node.name"].as_str())
        {
            sinks.insert(node, name);
        } else if kind(object, "Metadata") {
            for entry in object["metadata"].as_array().into_iter().flatten() {
                let Some(name) = entry["value"]["name"].as_str() else {
                    continue;
                };
                if entry["key"] == "default.audio.sink" {
                    graph.default_sink = Some(name.to_owned());
                } else if entry["key"] == "default.configured.audio.sink" {
                    configured_sink = Some(name.to_owned());
                }
            }
        }
    }
    if graph.default_sink.is_none() {
        graph.default_sink = configured_sink.or_else(|| {
            (sinks.len() == 1)
                .then(|| sinks.values().next().copied().map(str::to_owned))
                .flatten()
        });
    }
    for object in &objects {
        if !kind(object, "Node") {
            continue;
        }
        let info = &object["info"];
        let props = &info["props"];
        let input = match props["media.class"].as_str() {
            Some("Stream/Input/Audio") => true,
            Some("Stream/Output/Audio") => false,
            _ => continue,
        };
        // A paused stream takes and gives no sound. A stream that records what an output plays,
        // or that only draws a level meter, is not on a microphone.
        let monitor =
            |key: &str| props[key] == true || props[key] == "true" || id(&props[key]) == Some(1);
        // A PulseAudio monitor can also be identified by its incoming link from a sink,
        // even when the client did not set the capture flags.
        let node = id(&object["id"]);
        if info["state"] != "running"
            || (input
                && (monitor("stream.capture.sink")
                    || monitor("stream.monitor")
                    || links
                        .iter()
                        .any(|(from, to)| Some(*to) == node && sinks.contains_key(from))))
        {
            continue;
        }
        let client = id(&props["client.id"]).and_then(|client| clients.get(&client));
        let said = |key: &str| {
            let own = &props[key];
            match client {
                Some(client) if own.is_null() => &client[key],
                _ => own,
            }
        };
        let number = |value: &Value| u32::try_from(id(value)?).ok();
        let (Some(binary), Some(serial)) = (
            said("application.process.binary").as_str(),
            number(&props["object.serial"]),
        ) else {
            continue;
        };
        graph.streams.push(Stream {
            binary: binary.to_owned(),
            pid: number(said("application.process.id")).unwrap_or(0),
            serial,
            input,
            sink: node.and_then(|node| {
                let from_here = links.iter().filter(|(from, _)| *from == node);
                let name = from_here.filter_map(|(_, to)| sinks.get(to)).next()?;
                Some((*name).to_owned())
            }),
        });
    }
    Some(graph)
}

/// The parent of a process, from the text of its `/proc/<id>/stat`.
pub fn parent_in_stat(stat: &str) -> Option<u32> {
    // The name in brackets may hold spaces and brackets, so read from the last one.
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From PipeWire 1.0.5: a call program (`zoom`, a native client) on the virtual microphone,
    /// a music player, two recorders (one of them on the speaker's monitor), and a tone.
    const CALL: &[u8] = include_bytes!("pipewire_call.json");

    fn stream(binary: &str, pid: u32, serial: u32, input: bool, sink: Option<&str>) -> Stream {
        Stream {
            binary: binary.into(),
            pid,
            serial,
            input,
            sink: sink.map(str::to_owned),
        }
    }

    #[test]
    fn a_captured_dump_gives_the_running_streams_without_monitor_recorders() {
        let mut graph = read(CALL).unwrap();
        graph.streams.sort_by_key(|stream| stream.serial);
        assert_eq!(graph.default_sink.as_deref(), Some("speaker"));
        let speaker = Some("speaker");
        assert_eq!(
            graph.streams,
            [
                stream("zoom", 34, 55, false, speaker),
                stream("zoom", 34, 56, true, None),
                stream("music", 35, 57, false, speaker),
                stream("pacat", 33, 58, false, speaker),
                // Serial 59 records the monitor of the speaker.
                stream("pacat", 36, 60, true, None),
            ]
        );
    }

    #[test]
    fn pulse_monitors_are_not_microphones_even_without_a_capture_flag() {
        let mut objects: Vec<Value> = serde_json::from_slice(CALL).unwrap();
        let node = objects.iter_mut().find(|o| o["id"] == 56).unwrap();
        node["info"]["props"]["stream.capture.sink"] = Value::Null;
        let graph = read(&serde_json::to_vec(&objects).unwrap()).unwrap();
        assert!(!graph.streams.iter().any(|s| s.serial == 59));
        assert!(graph.streams.iter().any(|s| s.serial == 60 && s.input));
    }

    #[test]
    fn string_client_ids_resolve_and_inactive_links_do_not_route_calls() {
        let dump = br#"[
            {"id":7,"type":"PipeWire:Interface:Client","info":{"props":{"application.process.binary":"teams-for-linux","application.process.id":"41"}}},
            {"id":8,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Audio/Sink","node.name":"speaker"}}},
            {"id":9,"type":"PipeWire:Interface:Node","info":{"state":"running","props":{"client.id":"7","media.class":"Stream/Input/Audio","object.serial":"23"}}},
            {"id":10,"type":"PipeWire:Interface:Node","info":{"state":"running","props":{"client.id":"7","media.class":"Stream/Input/Audio","object.serial":24,"stream.monitor":"1"}}},
            {"id":11,"type":"PipeWire:Interface:Node","info":{"state":"running","props":{"client.id":"7","media.class":"Stream/Output/Audio","object.serial":25}}},
            {"type":"PipeWire:Interface:Link","info":{"output-node-id":8,"input-node-id":9,"state":"paused"}},
            {"type":"PipeWire:Interface:Link","info":{"output-node-id":11,"input-node-id":8,"state":"error"}}
        ]"#;
        let graph = read(dump).unwrap();
        assert_eq!(
            graph.streams,
            [
                stream("teams-for-linux", 41, 23, true, None),
                stream("teams-for-linux", 41, 25, false, None),
            ]
        );
        assert!(graph.voice(|_| true).is_none());
    }

    #[test]
    fn a_program_with_one_playing_stream_is_singled_out() {
        let mut graph = read(CALL).unwrap();
        assert_eq!(graph.voice(|pid| pid == 34).map(|s| s.serial), Some(55));
        assert_eq!(graph.voice(|pid| pid == 36), None, "it only records");
        assert_eq!(graph.voice(|_| true), None, "several streams");
        let mut second = stream("zoom", 34, 90, false, Some("speaker"));
        graph.streams.push(second.clone());
        assert_eq!(graph.voice(|pid| pid == 34), None);
        second.sink = None;
        graph.streams.pop();
        graph.streams.push(second);
        assert_eq!(graph.voice(|pid| pid == 34).map(|s| s.serial), Some(55));
    }

    #[test]
    fn a_stream_that_is_being_recorded_keeps_its_output() {
        // Node 52 (the call) also feeds a recorder, listed after the speaker.
        let dump = String::from_utf8(CALL.to_vec()).unwrap();
        let link = r#"{"type": "PipeWire:Interface:Link",
            "info": {"output-node-id": 52, "input-node-id": 999}}"#;
        let dump = format!("{},\n{link}\n]", dump.trim_end().trim_end_matches(']'));
        let graph = read(dump.as_bytes()).unwrap();
        assert_eq!(graph.voice(|pid| pid == 34).map(|s| s.serial), Some(55));
    }

    #[test]
    fn something_else_than_a_dump_is_refused() {
        assert_eq!(read(b""), None);
        assert_eq!(read(b"Failure: no server"), None);
        assert_eq!(read(b"{}"), None);
        assert_eq!(read(b"[]"), Some(Graph::default()));
    }

    #[test]
    fn the_parent_is_read_past_a_name_with_brackets() {
        assert_eq!(parent_in_stat("12 (Web Content) S 7 12 12 0"), Some(7));
        assert_eq!(parent_in_stat("12 (a) b) (c) R 9 0"), Some(9));
        assert_eq!(parent_in_stat("12"), None);
    }

    #[test]
    fn default_sink_falls_back_to_configured_or_sole_sink() {
        let configured = br#"[
            {"id": 10, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Sink", "node.name": "hdmi"}}},
            {"id": 11, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Sink", "node.name": "headset"}}},
            {"id": 20, "type": "PipeWire:Interface:Metadata", "metadata": [
                {"key": "default.configured.audio.sink", "value": {"name": "headset"}}
            ]}
        ]"#;
        assert_eq!(
            read(configured).unwrap().default_sink.as_deref(),
            Some("headset")
        );

        let sole = br#"[
            {"id": 10, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Sink", "node.name": "speaker"}}}
        ]"#;
        assert_eq!(read(sole).unwrap().default_sink.as_deref(), Some("speaker"));

        let ambiguous = br#"[
            {"id": 10, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Sink", "node.name": "hdmi"}}},
            {"id": 11, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Sink", "node.name": "headset"}}}
        ]"#;
        assert_eq!(read(ambiguous).unwrap().default_sink, None);
    }
}
