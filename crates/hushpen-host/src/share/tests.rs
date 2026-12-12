use super::http::{Head, Limits, MAX_AUDIO, PER_MINUTE, multipart, respond};
use super::*;
use std::time::Instant;

#[test]
fn shared_tls_rechecks_revocation_on_the_same_connection() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
    use std::io::{BufRead, BufReader, Read};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicBool;

    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    let (key, _) = shared(data);
    let workers = workers(data);
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let url = tls::address(data, addr.ip()).unwrap();
    assert_eq!(url, tls::address(data, addr.ip()).unwrap());
    let prefix = format!("https://{}:{PORT}/hushpen-tls/", addr.ip());
    let pin = url
        .strip_prefix(&prefix)
        .unwrap()
        .strip_suffix("/v1")
        .unwrap();
    let mut roots = RootCertStore::empty();
    roots
        .add(URL_SAFE_NO_PAD.decode(pin).unwrap().into())
        .unwrap();
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let conn = ClientConnection::new(Arc::new(config), addr.ip().into()).unwrap();
    let socket = TcpStream::connect(addr).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(StreamOwned::new(conn, socket));
    let request = |reader: &mut BufReader<StreamOwned<ClientConnection, TcpStream>>| {
        let stream = reader.get_mut();
        write!(
            stream,
            "GET /v1/models HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {key}\r\n\r\n"
        )
        .unwrap();
        stream.flush().unwrap();
        let mut lines = reader.by_ref().lines().map(Result::unwrap);
        let status = lines.next().unwrap();
        let headers: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
        let length = headers
            .iter()
            .find_map(|h| h.strip_prefix("Content-Length: "))
            .unwrap();
        reader
            .read_exact(&mut vec![0; length.parse().unwrap()])
            .unwrap();
        status
    };
    std::thread::scope(|scope| {
        let (socket, _) = listener.accept().unwrap();
        let server = scope.spawn(|| {
            let _ = http::serve(
                socket,
                &workers,
                data,
                &Limits::default(),
                &AtomicBool::new(false),
            );
        });
        assert_eq!(request(&mut reader), "HTTP/1.1 200 OK");
        answer(data, Change::Revoke("Brother".into())).unwrap();
        assert_eq!(request(&mut reader), "HTTP/1.1 401 Unauthorized");
        drop(reader);
        server.join().unwrap();
    });
    workers.shutdown();
}

fn head(method: &str, path: &str, headers: &[(&str, &str)]) -> Head {
    Head {
        method: method.into(),
        path: path.into(),
        headers: headers
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect(),
    }
}

fn workers(folder: &Path) -> Arc<Workers> {
    let missing = folder.join("missing-worker");
    Workers::start(missing.clone(), missing, folder).unwrap()
}

/// A config with sharing on and keys for Brother and Sister, as the sheet would leave it.
fn shared(data: &Path) -> (String, String) {
    answer(
        data,
        Change::Set {
            on: true,
            networks: first_networks(),
        },
    )
    .unwrap();
    let interfaces = [("eno1".into(), "192.168.1.20".parse().unwrap())];
    let key = |name: &str| match answer_on(data, Change::Add(name.into()), &interfaces).unwrap() {
        ModelsReply::Share { share } => share.new_key.unwrap(),
        _ => panic!("no share reply"),
    };
    (key("Brother"), key("Sister"))
}

fn status_of(
    request: &Head,
    body: &[u8],
    data: &Path,
    limits: &Limits,
    workers: &Arc<Workers>,
) -> u16 {
    let config = load(data);
    let mut body = io::BufReader::new(io::Cursor::new(body.to_vec()));
    respond(request, &mut body, &config, limits, workers, data)
        .1
        .status
}

#[test]
fn only_a_current_key_gets_in() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    let workers = workers(data);
    let limits = Limits::default();
    let (brother, sister) = shared(data);
    let models = |auth: Option<String>| {
        let headers = auth
            .map(|value| vec![("Authorization".to_owned(), value)])
            .unwrap_or_default();
        let request = Head {
            method: "GET".into(),
            path: "/v1/models".into(),
            headers,
        };
        status_of(&request, b"", data, &limits, &workers)
    };
    assert_eq!(models(None), 401, "no key");
    assert_eq!(models(Some("Bearer hp-wrong".into())), 401, "bad key");
    assert_eq!(models(Some(brother.clone())), 401, "no Bearer scheme");
    assert_eq!(models(Some(format!("Bearer {brother}"))), 200, "good key");
    assert_eq!(models(Some(format!("bearer {sister}"))), 200);
    answer(data, Change::Revoke("Brother".into())).unwrap();
    assert_eq!(
        models(Some(format!("Bearer {brother}"))),
        401,
        "revoked key"
    );
    assert_eq!(
        models(Some(format!("Bearer {sister}"))),
        200,
        "others keep theirs"
    );
    // The file keeps only hashes, never a key.
    let text = std::fs::read_to_string(path(data)).unwrap();
    assert!(!text.contains(&sister) && text.contains(&digest(&sister)));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(path(data)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // Sharing off refuses even a good key.
    answer(
        data,
        Change::Set {
            on: false,
            networks: first_networks(),
        },
    )
    .unwrap();
    assert_eq!(models(Some(format!("Bearer {sister}"))), 503);
    workers.shutdown();
}

#[test]
fn big_bodies_are_refused_before_they_are_read() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    let workers = workers(data);
    let limits = Limits::default();
    let (brother, _) = shared(data);
    let auth = format!("Bearer {brother}");
    for (field, value, expected) in [
        ("Content-Length", "1", 400),
        ("Transfer-Encoding", "chunked", 411),
    ] {
        let get = head(
            "GET",
            "/v1/models",
            &[("Authorization", &auth), (field, value)],
        );
        assert_eq!(status_of(&get, b"", data, &limits, &workers), expected);
    }
    let too_big = (MAX_AUDIO + 1).to_string();
    let request = head(
        "POST",
        "/v1/audio/transcriptions",
        &[("Authorization", &auth), ("Content-Length", &too_big)],
    );
    // The body is empty: a 413 that tried to read it would fail with 400 instead.
    assert_eq!(status_of(&request, b"", data, &limits, &workers), 413);
    let chat = head(
        "POST",
        "/v1/chat/completions",
        &[("Authorization", &auth), ("Content-Length", "2000000")],
    );
    assert_eq!(status_of(&chat, b"", data, &limits, &workers), 413);
    let streamed = head(
        "POST",
        "/v1/audio/transcriptions",
        &[("Authorization", &auth), ("Transfer-Encoding", "chunked")],
    );
    assert_eq!(status_of(&streamed, b"", data, &limits, &workers), 411);
    workers.shutdown();
}

#[test]
fn each_person_has_a_rate_limit() {
    let limits = Limits::default();
    let now = Instant::now();
    for _ in 0..PER_MINUTE {
        assert!(limits.allow("Brother", now));
    }
    assert!(!limits.allow("Brother", now));
    assert!(
        limits.allow("Sister", now),
        "one person never blocks another"
    );
    assert!(limits.allow("Brother", now + Duration::from_secs(61)));
}

#[test]
fn binds_follow_the_ticked_networks_and_never_a_public_address() {
    let ip = |text: &str| text.parse::<IpAddr>().unwrap();
    let interfaces = [
        ("eno1".to_owned(), ip("192.168.1.20")),
        ("docker0".to_owned(), ip("172.17.0.1")),
        ("tailscale0".to_owned(), ip("100.101.2.3")),
        ("Tailscale".to_owned(), ip("100.100.2.4")),
        ("utun1".to_owned(), ip("100.100.2.5")),
        ("utun1".to_owned(), ip("fd7a:115c:a1e0::10")),
        ("utun2".to_owned(), ip("100.100.2.6")),
        ("en0".to_owned(), ip("100.80.0.21")),
        ("docker0".to_owned(), ip("100.80.0.20")),
        ("eth1".to_owned(), ip("203.0.113.9")),
        ("eth1".to_owned(), ip("0.0.0.0")),
        ("eno1".to_owned(), ip("fe80::1")),
    ];
    let pick = |home, tailscale| binds(Networks { home, tailscale }, &interfaces);
    let lan = ip("192.168.1.20");
    let tail = ip("100.101.2.3");
    assert_eq!(pick(true, false), [lan]);
    assert_eq!(
        pick(false, true),
        [tail, ip("100.100.2.4"), ip("100.100.2.5")]
    );
    assert_eq!(
        pick(true, true),
        [lan, tail, ip("100.100.2.4"), ip("100.100.2.5")]
    );
    assert!(pick(false, false).is_empty());
    assert!(allowed_peer(lan, ip("192.168.1.30")));
    assert!(allowed_peer(lan, ip("::ffff:10.0.0.2")));
    assert!(allowed_peer(tail, ip("100.80.0.1")));
    assert!(!allowed_peer(lan, ip("100.80.0.1")));
    assert!(!allowed_peer(tail, ip("192.168.1.30")));
    for local in [lan, tail] {
        assert!(!allowed_peer(local, ip("203.0.113.9")));
        assert!(!allowed_peer(local, ip("2001:db8::1")));
    }
}

#[test]
fn legacy_wildcard_configs_keep_keys_and_only_explicit_networks() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    std::fs::create_dir_all(data.join("config")).unwrap();
    for home in [false, true] {
        let old = serde_json::json!({
            "on": true,
            "networks": {"home": home, "tailscale": false, "all": true},
            "keys": [{"name": "Brother", "sha256": digest("hp-old")}],
        });
        std::fs::write(path(data), old.to_string()).unwrap();
        let config = load(data);
        assert_eq!(config.on, home);
        assert_eq!(
            config.networks,
            Networks {
                home,
                tailscale: false
            }
        );
        assert_eq!(person(&config, Some("Bearer hp-old")), Some("Brother"));
        answer_on(
            data,
            Change::Set {
                on: false,
                networks: config.networks,
            },
            &[],
        )
        .unwrap();
        assert!(
            !std::fs::read_to_string(path(data))
                .unwrap()
                .contains("\"all\"")
        );
        assert_eq!(load(data).keys, config.keys);
    }
}

#[test]
fn refuses_enabled_empty_selection_and_keys_without_addresses() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    let interfaces = [("eno1".into(), "192.168.1.20".parse().unwrap())];
    let add = || Change::Add("Brother".into());
    assert!(answer_on(data, add(), &interfaces).is_err());
    let no_networks = Change::Set {
        on: true,
        networks: Networks::default(),
    };
    assert_eq!(
        answer_on(data, no_networks, &interfaces)
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput,
    );
    assert!(!path(data).exists());
    let tail = Networks {
        home: false,
        tailscale: true,
    };
    answer_on(
        data,
        Change::Set {
            on: true,
            networks: tail,
        },
        &interfaces,
    )
    .unwrap();
    assert_eq!(
        answer_on(data, add(), &interfaces).unwrap_err().kind(),
        io::ErrorKind::NotConnected,
    );
    assert!(load(data).keys.is_empty());
}

#[test]
fn multipart_gives_the_file_and_the_fields() {
    let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nwhisper-1\r\n\
--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"clip.m4a\"\r\n\
Content-Type: audio/mp4\r\n\r\nAB\r\nCD\r\n--XyZ--\r\n";
    let upload = multipart("multipart/form-data; boundary=XyZ", body).unwrap();
    assert_eq!(upload.file, b"AB\r\nCD");
    assert_eq!(upload.file_name, "clip.m4a");
    assert_eq!(upload.fields["model"], "whisper-1");
    assert!(multipart("application/json", body).is_none());
    assert!(
        multipart("multipart/form-data; boundary=XyZ", b"--XyZ--\r\n").is_none(),
        "no file part"
    );
}

#[test]
fn names_are_checked_before_a_key_is_made() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    shared(data);
    assert!(answer(data, Change::Add("  ".into())).is_err());
    assert!(
        answer(data, Change::Add("brother".into())).is_err(),
        "same name"
    );
    assert!(answer(data, Change::Add("x".repeat(41))).is_err());
}

#[test]
fn an_owner_job_stops_a_shared_one_and_goes_first() {
    let folder = tempfile::tempdir().unwrap();
    let workers = workers(folder.path());
    assert!(workers.claim_shared(Part::Speech, Duration::ZERO));
    let holder = Arc::clone(&workers);
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        holder.release(Part::Speech);
    });
    assert!(
        workers.claim(Part::Speech),
        "the owner waits for the shared job"
    );
    release.join().unwrap();
    assert!(
        !workers.claim_shared(Part::Speech, Duration::from_millis(100)),
        "a shared request waits behind the owner"
    );
    assert!(
        !workers.claim(Part::Speech),
        "owner against owner refuses as before"
    );
    workers.release(Part::Speech);
    assert!(workers.claim_shared(Part::Speech, Duration::ZERO));
    workers.shutdown();
}

#[test]
fn owner_wakes_as_soon_as_the_shared_job_yields() {
    let folder = tempfile::tempdir().unwrap();
    let workers = workers(folder.path());
    let part = Part::Cleanup;
    assert!(workers.claim_shared(part, Duration::ZERO));
    std::thread::scope(|scope| {
        let owner = scope.spawn(|| workers.claim(part));
        let until = Instant::now() + Duration::from_secs(1);
        while !workers.owner_waits(part) {
            assert!(Instant::now() < until, "owner did not reach the wait");
            std::thread::yield_now();
        }
        let released = Instant::now();
        workers.release(part);
        assert!(owner.join().unwrap());
        assert!(released.elapsed() < Duration::from_millis(45));
        workers.release(part);
    });
    workers.shutdown();
}

#[test]
fn shared_requests_wake_on_release() {
    let folder = tempfile::tempdir().unwrap();
    let workers = workers(folder.path());
    for part in [Part::Speech, Part::Cleanup] {
        assert!(workers.claim(part));
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| workers.claim_shared(part, Duration::from_secs(1)));
            std::thread::sleep(Duration::from_millis(5));
            let released = Instant::now();
            workers.release(part);
            assert!(waiter.join().unwrap());
            assert!(released.elapsed() < Duration::from_millis(45));
            workers.release(part);
        });
    }
    workers.shutdown();
}
