//! Paired Noise connections carry the same frames as local worker pipes.

pub mod discovery;
mod pairing;
mod stream;
pub mod sync;
#[cfg(feature = "test-support")]
pub mod test_computer;

pub use pairing::{PairOffer, PairingWindow, QrPayload};
pub use stream::{
    Identity, RemoteControl, RemoteReader, RemoteStream, RemoteWriter, Resolver, Session,
};

use hushpen_core::protocol::{self, FrameKind};
use hushpen_core::remote::UnloadRule;
use hushpen_core::remote::manage::{ModelsReply, ModelsRequest};
use serde_json::json;
use std::io::{self, Read, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerKind {
    Speech,
    Cleanup,
    /// The `models` session of D-59: list, download, delete, load, unload, keep, status.
    Models,
    /// The relay for notes and history: sealed pages the server stores and cannot read.
    Sync,
}

/// Sends one `models` request on a new connection and waits for the answer. A Download
/// answers only after the file is fetched and verified, so this can wait for minutes.
pub fn models_call(mut stream: RemoteStream, request: &ModelsRequest) -> io::Result<ModelsReply> {
    select_worker(&mut stream, WorkerKind::Models)?;
    stream.allow_idle_wait()?;
    models_exchange(&mut stream, request)
}

fn models_exchange(
    stream: &mut (impl Read + Write),
    request: &ModelsRequest,
) -> io::Result<ModelsReply> {
    let value = serde_json::to_value(request).map_err(io::Error::other)?;
    protocol::write_json(stream, &value).map_err(io::Error::other)?;
    let frame = protocol::read_frame(stream)
        .map_err(io::Error::other)?
        .ok_or_else(|| invalid("the server closed the models session"))?;
    if frame.kind != FrameKind::Json {
        return Err(invalid("invalid models reply"));
    }
    serde_json::from_slice(&frame.payload).map_err(|_| invalid("invalid models reply"))
}

/// Selects a worker before its unchanged Hello and Ready frames.
pub fn select_worker(writer: &mut impl Write, kind: WorkerKind) -> io::Result<()> {
    select_worker_with_rule(writer, kind, None)
}

pub fn select_worker_with_rule(
    writer: &mut impl Write,
    kind: WorkerKind,
    rule: Option<UnloadRule>,
) -> io::Result<()> {
    let mut value = json!({"type": "remote_worker", "kind": match kind {
        WorkerKind::Speech => "speech",
        WorkerKind::Cleanup => "cleanup",
        WorkerKind::Models => "models",
        WorkerKind::Sync => "sync",
    }});
    if let Some(rule) = rule {
        value["unload"] = match rule {
            UnloadRule::KeepLoaded => json!({"kind":"keepLoaded"}),
            UnloadRule::AfterIdle(minutes) if (1..=1440).contains(&minutes) => {
                json!({"kind":"afterIdle","minutes":minutes})
            }
            UnloadRule::AfterIdle(_) => return Err(invalid("invalid idle minutes")),
            UnloadRule::WhenMemoryLow => json!({"kind":"whenMemoryLow"}),
        };
    }
    protocol::write_json(writer, &value).map_err(io::Error::other)
}

pub fn read_worker(reader: &mut impl Read) -> io::Result<WorkerKind> {
    read_worker_options(reader).map(|(kind, _)| kind)
}

pub fn read_worker_options(reader: &mut impl Read) -> io::Result<(WorkerKind, Option<UnloadRule>)> {
    let frame = protocol::read_frame(reader)
        .map_err(io::Error::other)?
        // A health probe hangs up right after the handshake; callers tell it apart by this kind.
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "missing worker choice"))?;
    if frame.kind != FrameKind::Json || frame.payload.len() > 256 {
        return Err(invalid("invalid worker choice"));
    }
    let value: serde_json::Value =
        serde_json::from_slice(&frame.payload).map_err(|_| invalid("invalid worker choice"))?;
    if value["type"] != "remote_worker" {
        return Err(invalid("invalid worker choice"));
    }
    let kind = match value["kind"].as_str() {
        Some("speech") => WorkerKind::Speech,
        Some("cleanup") => WorkerKind::Cleanup,
        Some("models") => WorkerKind::Models,
        Some("sync") => WorkerKind::Sync,
        _ => return Err(invalid("unknown worker kind")),
    };
    let rule = value
        .get("unload")
        .map(|value| {
            let object = value
                .as_object()
                .ok_or_else(|| invalid("invalid unload rule"))?;
            let idle = value["kind"] == "afterIdle";
            if object.len() != if idle { 2 } else { 1 } {
                return Err(invalid("invalid unload rule"));
            }
            match value["kind"].as_str() {
                // Older apps still send the Server mode rule of phones (#186).
                Some("keepLoaded" | "whileServerModeOpen") => Ok(UnloadRule::KeepLoaded),
                Some("afterIdle") => value["minutes"]
                    .as_u64()
                    .filter(|minutes| (1..=1440).contains(minutes))
                    .map(|minutes| UnloadRule::AfterIdle(minutes as u32))
                    .ok_or_else(|| invalid("invalid idle minutes")),
                Some("whenMemoryLow") => Ok(UnloadRule::WhenMemoryLow),
                _ => Err(invalid("unknown unload rule")),
            }
        })
        .transpose()?;
    Ok((kind, rule))
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn validate_name(name: &str) -> io::Result<()> {
    if name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(invalid("invalid device name"));
    }
    Ok(())
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "device authentication failed",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_models_call_writes_one_request_and_reads_one_reply() {
        let mut reply = Vec::new();
        protocol::write_json(&mut reply, &json!({"type":"done"})).unwrap();
        struct Both(std::io::Cursor<Vec<u8>>, Vec<u8>);
        impl Read for Both {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0.read(buf)
            }
        }
        impl Write for Both {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.1.write(buf)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut both = Both(std::io::Cursor::new(reply), Vec::new());
        assert_eq!(
            models_exchange(&mut both, &ModelsRequest::List).unwrap(),
            ModelsReply::Done
        );
        let sent = protocol::read_frame(&mut both.1.as_slice())
            .unwrap()
            .unwrap();
        assert_eq!(sent.payload, br#"{"type":"list"}"#);
        let mut bytes = Vec::new();
        select_worker(&mut bytes, WorkerKind::Models).unwrap();
        assert_eq!(
            read_worker(&mut bytes.as_slice()).unwrap(),
            WorkerKind::Models
        );
        let mut bytes = Vec::new();
        select_worker(&mut bytes, WorkerKind::Sync).unwrap();
        assert_eq!(
            read_worker(&mut bytes.as_slice()).unwrap(),
            WorkerKind::Sync
        );
    }

    #[test]
    fn a_hang_up_before_the_worker_choice_reads_as_end_of_stream() {
        let empty: &[u8] = &[];
        let error = read_worker(&mut &*empty).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        let mut bytes = Vec::new();
        protocol::write_json(&mut bytes, &json!({"type":"other"})).unwrap();
        assert_ne!(
            read_worker(&mut bytes.as_slice()).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn worker_selection_preserves_optional_unload_rules() {
        for rule in [
            None,
            Some(UnloadRule::KeepLoaded),
            Some(UnloadRule::AfterIdle(30)),
            Some(UnloadRule::WhenMemoryLow),
        ] {
            let mut bytes = Vec::new();
            select_worker_with_rule(&mut bytes, WorkerKind::Speech, rule).unwrap();
            assert_eq!(
                read_worker_options(&mut bytes.as_slice()).unwrap(),
                (WorkerKind::Speech, rule)
            );
        }
        let mut old = Vec::new();
        protocol::write_json(
            &mut old,
            &json!({"type":"remote_worker","kind":"speech","unload":{"kind":"whileServerModeOpen"}}),
        )
        .unwrap();
        assert_eq!(
            read_worker_options(&mut old.as_slice()).unwrap(),
            (WorkerKind::Speech, Some(UnloadRule::KeepLoaded))
        );
        for unload in [
            json!(null),
            json!({"kind":"unknown"}),
            json!({"kind":"afterIdle","minutes":0}),
            json!({"kind":"afterIdle","minutes":1441}),
            json!({"kind":"afterIdle","minutes":"30"}),
            json!({"kind":"keepLoaded","minutes":1}),
        ] {
            let mut bytes = Vec::new();
            protocol::write_json(
                &mut bytes,
                &json!({"type":"remote_worker","kind":"speech","unload":unload}),
            )
            .unwrap();
            assert!(read_worker_options(&mut bytes.as_slice()).is_err());
        }
    }
}
