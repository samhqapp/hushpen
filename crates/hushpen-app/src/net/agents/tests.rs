use super::*;

fn head(text: &str) -> Head {
    read_head(&mut text.as_bytes()).unwrap().0
}

#[test]
fn agents_browser_credentials_and_routes() {
    let a = Access {
        port: 12345,
        key: "test".into(),
    };
    let h = |method: &str, host: &str, auth: &str, extra: &str| {
        head(&format!(
            "{method} HTTP/1.1\r\nHost: {host}\r\nAuthorization: {auth}\r\n{extra}\r\n"
        ))
    };
    let host = "127.0.0.1:12345";
    let get = "GET /health";
    let auth = "Bearer test";
    assert_eq!(authorize(&h(get, host, auth, ""), &a), Ok("health"));
    for extra in [
        "Origin: null\r\n",
        "Origin: local\r\n",
        "Sec-Fetch-Site: same-origin\r\n",
    ] {
        assert_eq!(
            authorize(&h(get, host, auth, extra), &a).unwrap_err().0,
            403
        );
    }
    for other in [
        "localhost:12345",
        "127.0.0.1",
        "127.0.0.1:12346",
        "example.invalid",
    ] {
        assert_eq!(authorize(&h(get, other, auth, ""), &a).unwrap_err().0, 403);
    }
    for invalid in ["", "Bearer wrong", "test"] {
        assert_eq!(
            authorize(&h(get, host, invalid, ""), &a).unwrap_err().0,
            401
        );
    }
    for route in [
        "POST /settings",
        "POST /v1/enable",
        "DELETE /v1/history",
        "OPTIONS /v1/clean",
        "GET /v1/ask",
    ] {
        assert_eq!(authorize(&h(route, host, auth, ""), &a).unwrap_err().0, 404);
    }
    assert_eq!(
        authorize(&h(get, host, auth, "Transfer-Encoding: chunked\r\n"), &a),
        Err(BAD)
    );
    for name in ["Host", "Content-Length", "Authorization", "Content-Type"] {
        let s = format!("GET / HTTP/1.1\r\n{name}: a\r\n{name}: b\r\n\r\n");
        assert!(read_head(&mut s.as_bytes()).is_err());
    }
    let mut bytes = vec![];
    send(&mut bytes, Err(BAD)).unwrap();
    assert!(
        !String::from_utf8(bytes)
            .unwrap()
            .to_lowercase()
            .contains("access-control")
    );
}
#[test]
fn agents_inputs_are_bounded_and_never_paths() {
    let check = |part, v: Value| {
        let body = v.to_string().into_bytes();
        parse(part, "application/json", &body, &model_names(part))
    };
    for value in [
        json!({"input":"a","speed":0}),
        json!({"input":"a","speed":2.1}),
        json!({"input":"a","model":"anything"}),
        json!({"input":"a","voice":false}),
        json!({"input":"a","response_format":"mp3"}),
        json!({"input":"a","file":"/tmp/a"}),
        json!({"path":"a"}),
        json!({"input":""}),
    ] {
        assert!(check("speak", value).is_err())
    }
    for part in ["history", "ask", "clean"] {
        assert!(check(part, json!({"input":"a","path":"a"})).is_err())
    }
    assert!(check("ask", json!({"input":"x".repeat(513)})).is_err());
    assert!(check("history", json!({"query":"xx"})).is_err());
    assert!(check("history", json!({"query":"abc"})).is_ok());
    assert!(check("clean", json!({"input":"x".repeat(MAX_TEXT+1)})).is_err());
    assert!(matches!(
        check(
            "speak",
            json!({"model":"speak","input":"hi","voice":"default","speed":1.5})
        ),
        Ok(Request::Speech(_, _, Some(1.5), false))
    ));
    assert!(matches!(
        check("history", json!({"count":true})),
        Ok(Request::History(None))
    ));
    let audio = |filename: &str| {
        let data = format!(
            "--abc\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\r\naudio\r\n--abc--\r\n"
        );
        parse(
            "transcribe",
            "multipart/form-data; boundary=abc",
            data.as_bytes(),
            &[],
        )
    };
    assert!(audio("test.wav").is_ok());
    for path in ["../file.wav", "C:\\file.wav", "/tmp/file.wav"] {
        assert!(audio(path).is_err())
    }
}

#[test]
fn agents_listener_permissions_rotation_and_shutdown() {
    let temp = tempfile::tempdir().unwrap();
    *lock(&LOG_DIR) = Some(temp.path().into());
    let store = hushpen_store::settings::SettingsStore::open(temp.path()).unwrap();
    let file = temp.path().join("agents.access");
    let (tx, _rx) = futures::channel::mpsc::unbounded();
    let config = file.clone();
    let sender = tx.clone();
    store.watch_agents(move |v| configure(v, &config, &sender));
    assert!(status().is_err() && !file.exists());
    let set = |key: &str, on: bool| store.set(&format!("agents.{key}"), json!(on)).unwrap();
    set("enabled", true);
    test().unwrap();
    let old = Access::read(&file).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let closed = AtomicBool::new(false);
    let req = head("POST /v1/clean HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n");
    let run = |part| process(&req, part, &mut &b""[..], &tx, &closed, &old, None);
    assert_eq!(run("ask").unwrap_err().0, 403);
    assert_eq!(run("history").unwrap_err().0, 403);
    for part in PARTS {
        set(part, true);
        assert_eq!(run(part), Err(TOO_BIG));
        set(part, false);
        assert_eq!(run(part).unwrap_err().0, 403);
    }
    set("clean", true);
    let active = Active::default();
    let token = active.token.clone();
    lock(&SERVER).as_mut().unwrap().active = Some(active);
    assert_eq!(run("clean"), Err(WAIT));
    rotate_key().unwrap();
    assert!(token.is_cancelled());
    assert!(key().unwrap() != old.key);
    assert_eq!(run("clean"), Err(CANCEL));
    test().unwrap();
    for _ in 0..51 {
        assert!(test_part("history").err().unwrap().contains("disabled"))
    }
    let rows = recent();
    assert_eq!(rows.len(), 50);
    assert!(rows.iter().all(|r| r.part == "history" && !r.done));
    assert!(rows.iter().all(|r| r.code == 403));
    assert!(!recent_page(50, 1).is_empty());
    clear_recent().unwrap();
    assert!(recent().is_empty());
    set("enabled", false);
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, old.port)).is_err());
    set("enabled", true);
    assert_eq!(Access::read(&file).unwrap().port, old.port);
    set("enabled", false);
    let busy = TcpListener::bind((Ipv4Addr::LOCALHOST, old.port)).unwrap();
    let prior = Access::read(&file).unwrap();
    set("enabled", true);
    let next = Access::read(&file).unwrap();
    assert!(port_changed() && prior.port != next.port && prior.key != next.key);
    let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, next.port)).unwrap();
    write!(
        socket,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
        next.port
    )
    .unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 401"));
    assert!(recent().is_empty());
    assert_eq!(refused_count(), 1);
    set("ask", true);
    {
        let mut guard = lock(&SERVER);
        let s = guard.as_mut().unwrap();
        s.limits.unanswered = 3;
        s.save_ask_pause();
    }
    set("enabled", false);
    set("enabled", true);
    assert!(ask_paused());
    set("ask", false);
    set("ask", true);
    assert!(!ask_paused());
    set("enabled", false);
    drop(busy);
}

/// Tools made for OpenAI work as they are, and a wrong name says which ones work.
#[test]
fn agents_model_names() {
    let send = |fields: &[(&str, &str)], names: &[Cow<'static, str>]| {
        let mut data = String::new();
        for (name, value) in fields {
            data += &format!(
                "--abc\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            );
        }
        data += "--abc\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\n\r\naudio\r\n--abc--\r\n";
        let kind = "multipart/form-data; boundary=abc";
        parse("transcribe", kind, data.as_bytes(), names).map(|_| ())
    };
    let names = ["transcribe".into(), "whisper-1".into(), "base".into()];
    for name in ["default", "transcribe", "whisper-1", "base"] {
        assert_eq!(send(&[("model", name)], &names), Ok(()), "{name}");
    }
    let openai = [
        ("model", "whisper-1"),
        ("response_format", "json"),
        ("temperature", "0"),
        ("prompt", "Hushpen"),
    ];
    assert_eq!(send(&openai, &names), Ok(()));
    for name in ["json", "text", "verbose_json"] {
        assert_eq!(send(&[("response_format", name)], &names), Ok(()), "{name}");
    }
    let refused = send(&[("response_format", "srt")], &names).unwrap_err();
    assert!(refused.0 == 400 && refused.1.contains("json, text, verbose_json"));
    assert_eq!(
        send(&[("model", "small")], &names).unwrap_err(),
        error(
            400,
            "Unknown model. These names work: default, transcribe, whisper-1, base."
        )
    );
    assert!(model_names("transcribe").contains(&"whisper-1".into()));
    assert!(model_names("speak").contains(&"tts-1".into()));
    assert!(model_names("history").is_empty());
}
#[test]
fn agents_answer_in_the_format_the_tool_asks_for() {
    let answer = |format: Format, language| {
        let body = format.answer("RIFF is a word", language, 1_500).unwrap();
        (body.kind, String::from_utf8(body.bytes).unwrap())
    };
    let json = |text: String| serde_json::from_str::<Value>(&text).unwrap();
    let (kind, text) = answer(Format::Json, "en");
    assert_eq!((kind, json(text)), (JSON, json!({"text":"RIFF is a word"})));
    assert_eq!(
        answer(Format::Text, "en"),
        ("text/plain; charset=utf-8", "RIFF is a word".to_owned())
    );
    let full = json!({"task":"transcribe","text":"RIFF is a word","duration":1.5,"language":"en"});
    assert_eq!(json(answer(Format::Verbose, "en").1), full);
    assert!(json(answer(Format::Verbose, "und").1)["language"].is_null());
    let mp3 = json!({"input":"a","response_format":"mp3"}).to_string();
    let refused = parse("speak", JSON, mp3.as_bytes(), &[]).err().unwrap();
    assert!(refused.0 == 400 && refused.1.contains("Only wav"));
}
/// The user's own dictation ends a request with "busy", and a new key ends it with "cancelled".
#[test]
fn agents_make_way_for_a_dictation() {
    let active = Active::default();
    active.token.cancel();
    assert_eq!(active.stopped(), CANCEL);
    active.dictating.store(true, Ordering::Release);
    assert_eq!(active.stopped(), WAIT);
}
#[test]
fn agents_ask_pause_and_history_rate_limit() {
    let mut l = Limits::default();
    let t = Instant::now();
    l.admit("history", t).unwrap();
    assert_eq!(l.admit("history", t).unwrap_err().0, 429);
    l.admit("history", t + Duration::from_secs(2)).unwrap();
    l.admit("ask", t).unwrap();
    assert_eq!(l.admit("ask", t).unwrap_err().0, 429);
    l.admit("ask", t + Duration::from_secs(15)).unwrap();
    l.admit("ask", t + Duration::from_secs(30)).unwrap();
    assert_eq!(
        l.admit("ask", t + Duration::from_secs(60)).unwrap_err().0,
        403
    );
}
#[test]
fn agents_deadlines_and_client_disconnect_cancel_work() {
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut peer = TcpStream::connect(socket.local_addr().unwrap()).unwrap();
    let (server, _) = socket.accept().unwrap();
    peer.write_all(b"x").unwrap();
    let mut reader = Timed {
        socket: &server,
        end: Instant::now() - Duration::from_secs(1),
    };
    assert_eq!(
        reader.read(&mut [0]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    reader.end = Instant::now() + Duration::from_secs(1);
    reader.read_exact(&mut [0]).unwrap();
    drop(peer);
    let (_sender, rx) = mpsc::channel();
    for timeout in [Duration::ZERO, Duration::from_secs(2)] {
        let token = CancelToken::default();
        let called = Arc::new(AtomicBool::new(false));
        let stopped = called.clone();
        token.on_cancel(move || stopped.store(true, Ordering::Release));
        assert_eq!(
            wait_for_reply(&rx, Some(&server), &token, timeout),
            Err(CANCEL)
        );
        assert!(called.load(Ordering::Acquire));
    }
}
