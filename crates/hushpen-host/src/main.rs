use hushpen_core::os::Os;
use hushpen_core::remote::{Device, Serves, UnloadRule};
use hushpen_host::Workers;
use hushpen_remote::{Identity, PairOffer, RemoteStream};
use hushpen_store::secrets::Secrets;
use serde_json::json;
use std::io;
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Options {
    data: PathBuf,
    listen: SocketAddr,
    host: String,
    name: String,
    asr: PathBuf,
    llm: PathBuf,
    rule: UnloadRule,
    pair: bool,
    json: bool,
    clients: bool,
    /// `unpair KEY_ID`: the client key to remove.
    unpair: Option<String>,
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("hushpen-host: {problem}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version") {
        println!("hushpen-host {}", hushpen_core::BUILD_VERSION);
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--help") {
        println!(
            "hushpen-host [pair [--json] | clients | unpair KEY_ID] --data-dir ROOT [--listen IP:PORT] [--host NAME] [--name NAME] [--asr PATH] [--llm PATH] [--unload keep|idle:MINUTES|memory]"
        );
        return Ok(());
    }
    let options = options(&args)?;
    std::fs::create_dir_all(options.data.join("config"))?;
    let initialization = state_lock(&options)?;
    if options.clients {
        return clients(&options);
    }
    if let Some(id) = &options.unpair {
        return unpair(&options, id);
    }
    let identity = identity(&options)?;
    if options.pair {
        return pair(&options, &identity);
    }
    drop(initialization);
    hushpen_store::log_file::install(
        &options.data.join("logs/host.log"),
        std::env::var("RUST_LOG").ok().as_deref(),
    )
    .map_err(io::Error::other)?;
    let listener = TcpListener::bind(options.listen)?;
    hushpen_host::clear_recordings(&options.data);
    hushpen_host::restore_run_on(options.asr.clone(), &options.data);
    let workers = Workers::start(
        options.asr.clone(),
        options.llm.clone(),
        &options.data.join("logs"),
    )?;
    #[cfg(target_os = "linux")]
    let _memory = hushpen_host::watch_memory(Arc::clone(&workers));
    hushpen_host::preload(&workers, &options.data);
    hushpen_host::keep_models(&workers);
    hushpen_host::share::start(Arc::clone(&workers), options.data.clone());
    let _advertisement = advertise(&options, &identity, listener.local_addr()?.port())?;
    eprintln!("hushpen-host listening on {}", listener.local_addr()?);
    let mut offer: Option<PairOffer> = None;
    let mut generation = None;
    let sessions = Arc::new(AtomicUsize::new(0));
    for socket in listener.incoming() {
        // One bad connection or a busy disk must not end the host for every paired device.
        let socket = match socket {
            Ok(socket) => socket,
            Err(problem) => {
                log::warn!("REMOTE_ACCEPT_FAILED {problem}");
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        if sessions.load(Ordering::Acquire) >= 32 {
            continue;
        }
        let opened = state_lock(&options).and_then(|state_lock| {
            let secrets = Secrets::open(&options.data.join("config")).map_err(io::Error::other)?;
            Ok((state_lock, secrets))
        });
        let (state_lock, secrets) = match opened {
            Ok(opened) => opened,
            Err(problem) => {
                log::warn!("REMOTE_STATE_FAILED connection refused: {problem}");
                continue;
            }
        };
        if let Some(bootstrap) = secrets.pair_offer()
            && generation.as_ref() != Some(&bootstrap)
        {
            offer = PairOffer::from_bootstrap(&bootstrap)
                .and_then(|mut offer| {
                    offer.open_window(&options.name)?;
                    Ok(offer)
                })
                .ok();
            generation = Some(bootstrap);
        }
        let pins = secrets.paired_clients();
        // Remove the durable offer before authentication, so a restart cannot replay it.
        if offer.is_some()
            && let Err(problem) = secrets.set_pair_offer(None)
        {
            log::warn!("PAIR_OFFER_KEPT connection refused: {problem}");
            continue;
        }
        let session = match RemoteStream::accept_with(
            socket,
            &identity,
            &pins,
            offer.as_mut(),
            Duration::from_secs(10),
            |peer_key| {
                let mut paired = pins.clone();
                if !paired.contains(&peer_key) {
                    paired.push(peer_key);
                }
                secrets
                    .set_paired_clients(&paired)
                    .map_err(io::Error::other)
            },
        ) {
            Ok(session) => session,
            Err(_) => {
                log::warn!("REMOTE_AUTH_FAILED connection refused");
                continue;
            }
        };
        if session.paired {
            offer = None;
        }
        seen(&options, &session.peer_key);
        drop(state_lock);
        let data = options.data.clone();
        let workers = Arc::clone(&workers);
        let rule = options.rule;
        let sessions = Arc::clone(&sessions);
        sessions.fetch_add(1, Ordering::AcqRel);
        std::thread::spawn(move || {
            match hushpen_host::serve_session(session.stream, workers, &data, rule) {
                // The app's Devices health probe connects and hangs up; that is not a failure.
                Err(problem) if problem.kind() == std::io::ErrorKind::UnexpectedEof => {
                    log::debug!("REMOTE_PROBE {problem}");
                }
                Err(problem) => log::warn!("REMOTE_SESSION_FAILED {problem}"),
                Ok(()) => {}
            }
            sessions.fetch_sub(1, Ordering::AcqRel);
        });
    }
    workers.shutdown();
    Ok(())
}

fn seen_path(options: &Options) -> PathBuf {
    options.data.join("config/clients-seen.json")
}

fn seen_times(options: &Options) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read(seen_path(options))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Remembers when each client key last connected, for `clients`. Called under the state lock.
fn seen(options: &Options, key: &[u8; 32]) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let mut times = seen_times(options);
    times.insert(key_id(key), json!(now));
    let text = serde_json::Value::Object(times).to_string();
    if let Err(problem) = hushpen_store::atomic::write(&seen_path(options), text.as_bytes()) {
        log::warn!("CLIENT_SEEN_SAVE_FAILED {problem}");
    }
}

/// One line per paired client: its key id (public) and when it last connected.
fn clients(options: &Options) -> io::Result<()> {
    let secrets = Secrets::open(&options.data.join("config")).map_err(io::Error::other)?;
    let times = seen_times(options);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs();
    for key in secrets.paired_clients() {
        let id = key_id(&key);
        let seen = times
            .get(&id)
            .and_then(serde_json::Value::as_u64)
            .map_or_else(
                || "never seen".to_owned(),
                |at| format!("last seen {} min ago", now.saturating_sub(at) / 60),
            );
        println!("{id}  {seen}");
    }
    Ok(())
}

/// Removes the client with key id `id`. A running host refuses it from the next connection.
fn unpair(options: &Options, id: &str) -> io::Result<()> {
    let secrets = Secrets::open(&options.data.join("config")).map_err(io::Error::other)?;
    let clients = secrets.paired_clients();
    let kept = without(&clients, id);
    if kept.len() == clients.len() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no paired client has key id {id}; run `hushpen-host clients`"),
        ));
    }
    secrets
        .set_paired_clients(&kept)
        .map_err(io::Error::other)?;
    let mut times = seen_times(options);
    if times.remove(id).is_some() {
        let text = serde_json::Value::Object(times).to_string();
        hushpen_store::atomic::write(&seen_path(options), text.as_bytes())
            .map_err(io::Error::other)?;
    }
    println!("Removed client {id}. {} paired clients left.", kept.len());
    Ok(())
}

/// The clients minus the one whose full key id is `id`; a prefix never matches.
fn without(clients: &[[u8; 32]], id: &str) -> Vec<[u8; 32]> {
    clients
        .iter()
        .filter(|key| key_id(key) != id.to_ascii_lowercase())
        .copied()
        .collect()
}

fn state_lock(options: &Options) -> io::Result<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(options.data.join("config/host.lock"))?;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(problem) => return Err(io::Error::other(problem)),
        }
    }
}

fn identity(options: &Options) -> io::Result<Identity> {
    let secrets = Secrets::open(&options.data.join("config")).map_err(io::Error::other)?;
    if let Some(private) = secrets.noise_private_key() {
        return Identity::from_private(private);
    }
    let identity = Identity::generate()?;
    secrets
        .set_noise_private_key(&identity.private())
        .map_err(io::Error::other)?;
    Ok(identity)
}

fn pair(options: &Options, identity: &Identity) -> io::Result<()> {
    let expires = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs()
        .saturating_add(120);
    let host = if options.host.is_empty() {
        format!("hushpen-{}.local", key_id(&identity.public()))
    } else {
        options.host.clone()
    };
    let offer = PairOffer::new(host, options.listen.port(), identity.public(), expires)?;
    let bootstrap = offer.to_bootstrap();
    Secrets::open(&options.data.join("config"))
        .map_err(io::Error::other)?
        .set_pair_offer(Some(&bootstrap))
        .map_err(io::Error::other)?;
    if options.json {
        println!(
            "{}",
            json!({"offer":bootstrap,"publicKey":identity.public(),"expires":expires})
        );
    } else {
        println!("Pairing code: {}\nExpires in 2 minutes.", offer.code());
        let qr = qrcode::QrCode::new(offer.qr_payload().as_bytes()).map_err(io::Error::other)?;
        println!(
            "{}",
            qr.render::<qrcode::render::unicode::Dense1x2>()
                .quiet_zone(true)
                .build()
        );
    }
    Ok(())
}

fn options(args: &[String]) -> io::Result<Options> {
    let executable = std::env::current_exe()?;
    let folder = executable
        .parent()
        .ok_or_else(|| io::Error::other("missing executable folder"))?;
    let mut options = Options {
        data: std::env::var_os("HUSHPEN_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_default(),
        listen: "0.0.0.0:47321".parse().map_err(io::Error::other)?,
        host: String::new(),
        name: "Hushpen server".into(),
        asr: folder.join(if cfg!(windows) {
            "hushpen-asr.exe"
        } else {
            "hushpen-asr"
        }),
        llm: folder.join(if cfg!(windows) {
            "hushpen-llm.exe"
        } else {
            "hushpen-llm"
        }),
        rule: UnloadRule::KeepLoaded,
        pair: false,
        json: false,
        clients: false,
        unpair: None,
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "pair" => options.pair = true,
            "clients" => options.clients = true,
            "unpair" => {
                options.unpair = Some(
                    args.next()
                        .ok_or_else(|| {
                            io::Error::new(io::ErrorKind::InvalidInput, "unpair needs a key id")
                        })?
                        .clone(),
                );
            }
            "--json" => options.json = true,
            "--data-dir" | "--listen" | "--host" | "--name" | "--asr" | "--llm" | "--unload" => {
                let value = args.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "missing option value")
                })?;
                match arg.as_str() {
                    "--data-dir" => options.data = value.into(),
                    "--listen" => options.listen = value.parse().map_err(io::Error::other)?,
                    "--host" => options.host = value.clone(),
                    "--name" => options.name = value.clone(),
                    "--asr" => options.asr = value.into(),
                    "--llm" => options.llm = value.into(),
                    "--unload" => options.rule = parse_rule(value)?,
                    _ => {}
                }
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "unknown option",
                ));
            }
        }
    }
    if options.data.as_os_str().is_empty() || !options.data.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "set an absolute --data-dir or HUSHPEN_DATA_DIR",
        ));
    }
    if !options.rule.allowed_on(Os::current()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unload rule is unavailable on this system",
        ));
    }
    Ok(options)
}

fn parse_rule(value: &str) -> io::Result<UnloadRule> {
    match value {
        // "open" was the Server mode rule. A service installed with it must still start (#186).
        "keep" | "open" => Ok(UnloadRule::KeepLoaded),
        "memory" => Ok(UnloadRule::WhenMemoryLow),
        value if value.starts_with("idle:") => value[5..]
            .parse::<u32>()
            .ok()
            .filter(|minutes| *minutes > 0 && *minutes <= 1440)
            .map(UnloadRule::AfterIdle)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "idle minutes must be 1 to 1440",
                )
            }),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unknown unload rule",
        )),
    }
}

fn key_id(key: &[u8; 32]) -> String {
    key[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn advertise(
    options: &Options,
    identity: &Identity,
    port: u16,
) -> io::Result<hushpen_remote::discovery::Advertisement> {
    let device = Device {
        id: key_id(&identity.public()),
        name: options.name.clone(),
        os: Os::current(),
        serves: Serves {
            speech: true,
            cleanup: true,
        },
    };
    let hostname = format!("hushpen-{}.local.", device.id);
    hushpen_remote::discovery::Advertisement::new(
        &device,
        &hostname,
        port,
        env!("CARGO_PKG_VERSION"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_options_require_an_explicit_absolute_data_folder() {
        assert!(options(&["--data-dir".into(), "relative".into()]).is_err());
        assert!(parse_rule("idle:0").is_err());
        assert!(parse_rule("idle:5").is_ok());
        assert_eq!(parse_rule("open").unwrap(), UnloadRule::KeepLoaded);
    }

    #[test]
    fn unpair_removes_only_the_client_with_that_full_key_id() {
        let (mac, test) = ([1; 32], [2; 32]);
        let id = key_id(&test);
        assert_eq!(without(&[mac, test], &id), [mac]);
        assert_eq!(without(&[mac, test], &id.to_uppercase()), [mac]);
        assert_eq!(without(&[mac, test], &id[..8]).len(), 2, "no prefix match");
        let parsed = options(&[
            "unpair".into(),
            id.clone(),
            "--data-dir".into(),
            std::env::current_dir().unwrap().display().to_string(),
        ])
        .unwrap();
        assert_eq!(parsed.unpair, Some(id));
        assert!(options(&["unpair".into()]).is_err());
    }
}
