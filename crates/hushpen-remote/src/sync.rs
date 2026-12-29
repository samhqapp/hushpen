//! The device side of a `sync` session: the relay on a paired server, reached over
//! the same encrypted connection as its models.

use crate::{RemoteStream, WorkerKind, select_worker};
use hushpen_core::protocol::{self, FrameKind};
use hushpen_core::sync::GroupKey;
use hushpen_core::sync::relay::{
    Failure, PULL_PAGES, Pushed, Refusal, Relay, Reply, Request, Span, Stream, VERSION,
};
use std::io::{Read, Write};

pub struct RelayClient<S> {
    stream: S,
    access: String,
    control: Option<crate::RemoteControl>,
}

impl<S> Drop for RelayClient<S> {
    fn drop(&mut self) {
        // EOF ends a sync session. Closing the cloned sockets without a FIN can
        // leave a Windows relay reading a reset after its last reply.
        if let Some(control) = &self.control {
            let _ = control.finish_writing();
        }
    }
}

impl RelayClient<RemoteStream> {
    /// Starts a `sync` session on a connection that has not chosen a worker yet.
    pub fn open(mut stream: RemoteStream, key: &GroupKey) -> Result<Self, Failure> {
        select_worker(&mut stream, WorkerKind::Sync)
            .map_err(|problem| Failure::Relay(problem.to_string()))?;
        let mut client = Self::greet(stream, key)?;
        client.control = Some(client.stream.control());
        Ok(client)
    }
}

impl<S: Read + Write> RelayClient<S> {
    /// Waits for the relay to say it is there. A server from before sync does not know
    /// the session and hangs up, which is the only way it can say so.
    pub fn greet(mut stream: S, key: &GroupKey) -> Result<Self, Failure> {
        let Ok(Some(frame)) = protocol::read_frame(&mut stream) else {
            return Err(Failure::Outdated);
        };
        match serde_json::from_slice(&frame.payload) {
            Ok(Reply::Ready { version }) if version == VERSION => Ok(Self {
                control: None,
                stream,
                access: key.access(),
            }),
            Ok(Reply::Ready { version }) if version < VERSION => Err(Failure::Outdated),
            Ok(Reply::Ready { .. }) => Err(Failure::Relay(
                "The server uses a newer sync than this app. Update Hushpen.".into(),
            )),
            Ok(Reply::Failed { detail }) => Err(Failure::Relay(detail)),
            _ => Err(unexpected()),
        }
    }

    fn read(&mut self) -> Result<Reply, Failure> {
        let frame = protocol::read_frame(&mut self.stream)
            .map_err(|problem| Failure::Relay(problem.to_string()))?
            .ok_or_else(|| Failure::Relay("The server closed the sync session.".into()))?;
        if frame.kind != FrameKind::Json {
            return Err(unexpected());
        }
        match serde_json::from_slice(&frame.payload).map_err(|_| unexpected())? {
            Reply::Failed { detail } => Err(Failure::Relay(detail)),
            reply => Ok(reply),
        }
    }

    fn ask(&mut self, request: &Request, page: Option<&[u8]>) -> Result<Reply, Failure> {
        let sent = |problem: protocol::FrameError| Failure::Relay(problem.to_string());
        let value = serde_json::to_value(request).map_err(|_| unexpected())?;
        protocol::write_json(&mut self.stream, &value).map_err(sent)?;
        if let Some(page) = page {
            protocol::write_frame(&mut self.stream, FrameKind::Binary, page).map_err(sent)?;
        }
        self.read()
    }
}

fn unexpected() -> Failure {
    Failure::Relay("The server sent a sync answer this app does not know.".into())
}

impl<S: Read + Write> Relay for RelayClient<S> {
    fn list(&mut self) -> Result<Vec<Stream>, Failure> {
        let request = Request::List {
            access: self.access.clone(),
        };
        match self.ask(&request, None)? {
            Reply::Streams { streams } => Ok(streams),
            Reply::Refused { .. } => Err(refused()),
            _ => Err(unexpected()),
        }
    }

    fn pull(&mut self, source: &str, after: u64) -> Result<Vec<Vec<u8>>, Failure> {
        let request = Request::Pull {
            access: self.access.clone(),
            source: source.to_owned(),
            after,
        };
        let spans = match self.ask(&request, None)? {
            Reply::Pages { spans } if spans.len() <= PULL_PAGES => spans,
            Reply::Refused { .. } => return Err(refused()),
            _ => return Err(unexpected()),
        };
        let mut pages = Vec::with_capacity(spans.len());
        for _ in &spans {
            let frame = protocol::read_frame(&mut self.stream)
                .map_err(|problem| Failure::Relay(problem.to_string()))?
                .filter(|frame| frame.kind == FrameKind::Binary)
                .ok_or_else(unexpected)?;
            pages.push(frame.payload);
        }
        Ok(pages)
    }

    fn push(
        &mut self,
        source: &str,
        span: Span,
        restart: bool,
        page: &[u8],
    ) -> Result<Pushed, Failure> {
        let request = Request::Push {
            access: self.access.clone(),
            source: source.to_owned(),
            span,
            restart,
        };
        match self.ask(&request, Some(page))? {
            Reply::Stored => Ok(Pushed::Stored),
            Reply::Refused {
                reason: Refusal::Behind { through },
            } => Ok(Pushed::Behind(through)),
            Reply::Refused {
                reason: Refusal::Full,
            } => Err(Failure::Full),
            Reply::Refused {
                reason: Refusal::Invalid,
            } => Err(refused()),
            _ => Err(unexpected()),
        }
    }
}

fn refused() -> Failure {
    Failure::Relay("The server refused the sync request.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{self, Cursor};

    /// What the relay will answer, and what the client wrote.
    struct Wire {
        answers: Cursor<Vec<u8>>,
        written: Vec<u8>,
    }

    impl Read for Wire {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.answers.read(buffer)
        }
    }

    impl Write for Wire {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.written.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    enum Answer {
        Json(serde_json::Value),
        Page(&'static [u8]),
    }

    fn wire(answers: Vec<Answer>) -> Wire {
        let mut bytes = Vec::new();
        for answer in answers {
            match answer {
                Answer::Json(value) => protocol::write_json(&mut bytes, &value).unwrap(),
                Answer::Page(page) => {
                    protocol::write_frame(&mut bytes, FrameKind::Binary, page).unwrap()
                }
            }
        }
        Wire {
            answers: Cursor::new(bytes),
            written: Vec::new(),
        }
    }

    fn ready() -> Answer {
        Answer::Json(json!({"type":"ready","version":VERSION}))
    }

    fn key() -> GroupKey {
        GroupKey::generate().unwrap()
    }

    #[test]
    fn a_server_from_before_sync_is_told_apart_from_a_broken_session() {
        let key = key();
        assert!(matches!(
            RelayClient::greet(wire(vec![]), &key),
            Err(Failure::Outdated)
        ));
        let legacy = wire(vec![Answer::Json(json!({"type":"ready","version":1}))]);
        assert!(matches!(
            RelayClient::greet(legacy, &key),
            Err(Failure::Outdated)
        ));
        let newer = wire(vec![Answer::Json(
            json!({"type":"ready","version":VERSION + 1}),
        )]);
        assert!(matches!(
            RelayClient::greet(newer, &key),
            Err(Failure::Relay(text)) if text.contains("Update Hushpen")
        ));
        let mut client = RelayClient::greet(wire(vec![ready()]), &key).unwrap();
        assert!(matches!(
            client.list(),
            Err(Failure::Relay(text)) if text.contains("closed")
        ));
    }

    #[test]
    fn requests_carry_the_token_and_never_the_page_key() {
        let key = key();
        let stream = json!({"source":"b","through":9,"pages":2,"bytes":70});
        let answers = vec![
            ready(),
            Answer::Json(json!({"type":"streams","streams":[stream]})),
            Answer::Json(json!({"type":"pages","spans":[
                {"after":0,"through":4},{"after":4,"through":9}
            ]})),
            Answer::Page(b"first"),
            Answer::Page(b"second"),
            Answer::Json(json!({"type":"stored"})),
            Answer::Json(json!({"type":"refused","reason":{"kind":"behind","through":3}})),
            Answer::Json(json!({"type":"refused","reason":{"kind":"full"}})),
            Answer::Json(json!({"type":"failed","detail":"The disk is read-only."})),
        ];
        let mut client = RelayClient::greet(wire(answers), &key).unwrap();
        let streams = client.list().unwrap();
        assert_eq!((streams[0].through, streams[0].pages), (9, 2));
        assert_eq!(
            client.pull("b", 0).unwrap(),
            [b"first".to_vec(), b"second".to_vec()]
        );
        let span = Span {
            after: 0,
            through: 3,
        };
        assert_eq!(client.push("a", span, false, b"sealed"), Ok(Pushed::Stored));
        assert_eq!(
            client.push("a", span, false, b"sealed"),
            Ok(Pushed::Behind(3))
        );
        assert_eq!(client.push("a", span, true, b"sealed"), Err(Failure::Full));
        assert_eq!(
            client.list(),
            Err(Failure::Relay("The disk is read-only.".into()))
        );

        let mut written = client.stream.written.as_slice();
        let mut requests = Vec::new();
        let mut pages = 0;
        while let Some(frame) = protocol::read_frame(&mut written).unwrap() {
            match frame.kind {
                FrameKind::Json => requests
                    .push(serde_json::from_slice::<serde_json::Value>(&frame.payload).unwrap()),
                FrameKind::Binary => {
                    assert_eq!(frame.payload, b"sealed");
                    pages += 1;
                }
            }
        }
        assert_eq!(pages, 3);
        assert_eq!(requests.len(), 6);
        assert_eq!(requests[1]["type"], "pull");
        assert_eq!(requests[1]["after"], 0);
        assert_eq!(requests[4]["restart"], true);
        let secret: String = key.secret().iter().map(|b| format!("{b:02x}")).collect();
        for request in &requests {
            assert_eq!(request["access"], key.access());
            assert!(!request.to_string().contains(&secret));
        }
    }

    #[test]
    fn a_relay_that_sends_too_many_or_wrong_frames_is_refused() {
        let key = key();
        let spans: Vec<_> = (0..=PULL_PAGES as u64)
            .map(|index| json!({"after":index,"through":index + 1}))
            .collect();
        let many = vec![ready(), Answer::Json(json!({"type":"pages","spans":spans}))];
        let mut client = RelayClient::greet(wire(many), &key).unwrap();
        assert!(client.pull("b", 0).is_err());
        let missing = vec![
            ready(),
            Answer::Json(json!({"type":"pages","spans":[{"after":0,"through":1}]})),
            Answer::Json(json!({"type":"stored"})),
        ];
        let mut client = RelayClient::greet(wire(missing), &key).unwrap();
        assert!(client.pull("b", 0).is_err());
        let wrong = vec![ready(), Answer::Json(json!({"type":"stored"}))];
        let mut client = RelayClient::greet(wire(wrong), &key).unwrap();
        assert!(client.list().is_err());
    }
}
