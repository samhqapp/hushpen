//! Device setup runs outside the UI thread and returns authenticated settings.

use crate::devices::{Devices, Request};
use crate::{device_ssh, remote_jobs, storage::Storage};
use gpui_kit::{App, Entity};
use hushpen_core::os::Os;
use hushpen_core::remote::{
    Device, Health, RemoteHost, Serves, UnloadRule, remote_hosts, ssh_hosts,
};
use hushpen_remote::{Identity, PairOffer};
use hushpen_store::settings::{RemoteDevice, Transport};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

enum Update {
    Hosts(Vec<RemoteHost>),
    Progress(String),
    Paired(RemoteDevice),
    Health(BTreeMap<String, Health>),
    Failed(String),
    Done,
}

/// Which cancel token a request runs on.
#[derive(Debug, PartialEq, Eq)]
enum Lane {
    /// Looking for machines: a new look stops the last one.
    Lookup,
    /// Never cancelled by another request.
    Own,
    /// Pairing and setups: a new one, or Cancel, stops the last one.
    Job,
}

fn lane(request: &Request) -> Lane {
    match request {
        Request::Hosts => Lane::Lookup,
        Request::Probe => Lane::Own,
        _ => Lane::Job,
    }
}

pub fn attach(devices: &Entity<Devices>, storage: Rc<Storage>, cx: &mut App) {
    // Pairing and setups share one job; looking for machines never stops it.
    let cancel = Rc::new(RefCell::new(Arc::new(AtomicBool::new(false))));
    let lookup = Rc::new(RefCell::new(Arc::new(AtomicBool::new(false))));
    cx.subscribe(devices, move |devices, request: &Request, cx| {
        if matches!(request, Request::Cancel) {
            cancel.borrow().store(true, Ordering::Release);
            return;
        }
        let side = matches!(request, Request::Hosts);
        // A probe runs on its own token: a sheet that closes (Cancel) or a new setup must not
        // drop its answer, or the device row stays on "Checking". Every probe is bounded by
        // the connect and tunnel timeouts, so it always reports.
        let own = Rc::new(RefCell::new(Arc::new(AtomicBool::new(false))));
        let cancel = match lane(request) {
            Lane::Lookup => &lookup,
            Lane::Own => &own,
            Lane::Job => &cancel,
        };
        cancel.borrow().store(true, Ordering::Release);
        let stopped = Arc::new(AtomicBool::new(false));
        *cancel.borrow_mut() = Arc::clone(&stopped);
        let identity = match remote_jobs::identity(&storage.secrets) {
            Ok(identity) => identity,
            Err(_) => {
                devices.update(cx, |view, cx| {
                    view.failed("The device key could not be saved.".into(), cx)
                });
                return;
            }
        };
        let request = request.clone();
        let settings = storage.settings.remote();
        let router = Arc::clone(&storage.remote);
        let (sender, receiver) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            if let Err(error) = run(
                request,
                identity,
                settings.devices,
                router,
                &stopped,
                &sender,
            ) && !side
                && !stopped.load(Ordering::Acquire)
            {
                let _ = sender.send(Update::Failed(error.to_string()));
            }
            let _ = sender.send(Update::Done);
        });
        let devices = devices.downgrade();
        let generation = Rc::clone(cancel);
        let token = Arc::clone(&*cancel.borrow());
        cx.spawn(async move |cx| {
            let deadline = Instant::now() + Duration::from_secs(300);
            let mut progress = Vec::new();
            loop {
                if token.load(Ordering::Acquire) || !Arc::ptr_eq(&token, &generation.borrow()) {
                    break;
                }
                let update = match receiver.try_recv() {
                    Ok(Update::Done) => break,
                    Ok(update) => update,
                    Err(TryRecvError::Disconnected) => break,
                    Err(TryRecvError::Empty) if Instant::now() < deadline => {
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await;
                        continue;
                    }
                    Err(TryRecvError::Empty) => {
                        token.store(true, Ordering::Release);
                        Update::Failed("Device setup timed out. Try again.".into())
                    }
                };
                let finished = matches!(&update, Update::Failed(_));
                if devices
                    .update(cx, |view, cx| match update {
                        Update::Hosts(hosts) => view.set_hosts(hosts, cx),
                        Update::Progress(step) => {
                            progress.push(step);
                            view.set_progress(progress.clone(), cx);
                        }
                        Update::Paired(device) => {
                            if let Err(error) = view.add_paired(device, cx) {
                                view.failed(error, cx);
                            }
                        }
                        Update::Health(health) => view.set_health(health, cx),
                        Update::Failed(error) => view.failed(error, cx),
                        Update::Done => {}
                    })
                    .is_err()
                {
                    token.store(true, Ordering::Release);
                    break;
                }
                if finished {
                    break;
                }
            }
        })
        .detach();
    })
    .detach();
}

fn run(
    request: Request,
    identity: Identity,
    devices: Vec<RemoteDevice>,
    router: Arc<remote_jobs::Router>,
    stopped: &AtomicBool,
    sender: &SyncSender<Update>,
) -> io::Result<()> {
    match request {
        Request::Cancel => Ok(()),
        Request::Hosts => {
            // Windows has no HOME variable.
            let config = std::env::home_dir()
                .and_then(|home| std::fs::read_to_string(home.join(".ssh/config")).ok())
                .unwrap_or_default();
            let status = device_ssh::tailscale_status(stopped);
            // A status that does not parse leaves the SSH hosts.
            let hosts = remote_hosts(&config, &status).unwrap_or_else(|_| ssh_hosts(&config));
            send(sender, Update::Hosts(hosts))
        }
        Request::Pair {
            bootstrap,
            device,
            transport,
        } => {
            let (address, static_public_key) =
                remote_jobs::authenticate_pair(&identity, &bootstrap, &router.resolver)?;
            send(
                sender,
                Update::Paired(paired(device, address, static_public_key, transport)),
            )
        }
        Request::SetupSsh { host } => {
            let source = ssh_source(&host, stopped)?;
            let uri = device_ssh::setup(&host, &source, stopped, |step| {
                let _ = sender.try_send(Update::Progress(step.label().into()));
            })?;
            let (address, key, tunnel) = pair_ssh(
                &identity,
                &uri,
                device_ssh::hostname(&host, stopped),
                device_ssh::tailscale(&host, stopped),
                |port| router.tunnels.address(&host, port),
                &router.resolver,
            )?;
            let device = Device {
                id: key_id(&key),
                name: host.clone(),
                os: Os::Linux,
                serves: Serves {
                    speech: true,
                    cleanup: true,
                },
            };
            send(
                sender,
                Update::Paired(paired(
                    device,
                    address,
                    key,
                    Transport::Ssh { host, tunnel },
                )),
            )
        }
        Request::Probe => {
            router.probe(&identity, &devices, stopped);
            send(sender, Update::Health(router.snapshot()))
        }
    }
}

/// Pairs at the first server address that answers, else through the SSH tunnel that `tunnel`
/// opens to the host port (D-55). Returns the server address to save, its key, and whether
/// only the tunnel reached it.
fn pair_ssh(
    identity: &Identity,
    bootstrap: &str,
    hostname: io::Result<String>,
    tailscale: io::Result<String>,
    tunnel: impl FnOnce(u16) -> io::Result<String>,
    resolver: &hushpen_remote::Resolver,
) -> io::Result<(String, [u8; 32], bool)> {
    let mut offer = PairOffer::from_bootstrap(bootstrap)?;
    let optional = |result: io::Result<String>| match result {
        Ok(output) => Ok(Some(output)),
        Err(problem) if problem.kind() == io::ErrorKind::Interrupted => Err(problem),
        Err(_) => Ok(None),
    };
    let hostname = optional(hostname)?;
    let tailscale = optional(tailscale)?;
    let hosts = hushpen_core::remote::ssh_pair_hosts(
        hostname.as_deref(),
        tailscale.as_deref().unwrap_or_default(),
        &offer.host,
    );
    let port = offer.port;
    let mut answered = None;
    let mut saved = None;
    for host in hosts {
        offer.host = host;
        match remote_jobs::authenticate_pair(identity, &offer.to_bootstrap(), resolver) {
            Ok((address, key)) => return Ok((address, key, false)),
            Err(problem) if unreachable(&problem) => {}
            Err(problem) => answered = Some(problem),
        }
        // Jobs try the first server address before the tunnel.
        saved.get_or_insert_with(|| remote_jobs::host_address(&offer.host, port));
    }
    if let Some(problem) = answered {
        return Err(problem);
    }
    let closed = || {
        io::Error::other(format!(
            "The Hushpen server program is running, but this computer cannot reach port {port} on the server, directly or through SSH. Check that `ssh <host>` works in Terminal, or open TCP port {port} in the server's firewall, then add the server again."
        ))
    };
    let local = tunnel(port).map_err(|_| closed())?;
    let (host, local_port) = local.rsplit_once(':').ok_or_else(closed)?;
    offer.host = host.to_owned();
    offer.port = local_port.parse().map_err(|_| closed())?;
    let (_, key) = remote_jobs::authenticate_pair(identity, &offer.to_bootstrap(), resolver)?;
    Ok((saved.ok_or_else(closed)?, key, true))
}

fn unreachable(problem: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(
        problem.kind(),
        TimedOut | ConnectionRefused | HostUnreachable | NetworkUnreachable | AddrNotAvailable
    )
}

fn ssh_source(host: &str, stopped: &AtomicBool) -> io::Result<device_ssh::Source> {
    #[cfg(all(debug_assertions, feature = "test-automation"))]
    if let Some(archive) = std::env::var_os("HUSHPEN_TEST_HOST_ARCHIVE") {
        let sha256 = std::env::var("HUSHPEN_TEST_HOST_SHA256").map_err(io::Error::other)?;
        let architecture = std::env::var("HUSHPEN_TEST_HOST_ARCH").map_err(io::Error::other)?;
        return Ok(device_ssh::Source::Local {
            archive: archive.into(),
            sha256,
            architecture,
        });
    }
    let executable = std::env::current_exe()?;
    let directory = executable
        .parent()
        .ok_or_else(|| io::Error::other("The app folder is unavailable."))?;
    // A signed macOS bundle keeps data files in Resources, not beside the executable.
    #[cfg(target_os = "macos")]
    let directory = &directory.join("../Resources/host");
    device_ssh::source(directory, env!("CARGO_PKG_VERSION"), || {
        device_ssh::architecture(host, stopped)
    })
}

fn paired(
    device: Device,
    address: String,
    static_public_key: [u8; 32],
    transport: Transport,
) -> RemoteDevice {
    RemoteDevice {
        device,
        address,
        static_public_key,
        transport,
        unload_rule: UnloadRule::KeepLoaded,
        speech_model: None,
    }
}

fn send(sender: &SyncSender<Update>, update: Update) -> io::Result<()> {
    sender
        .send(update)
        .map_err(|_| io::Error::other("device setup closed"))
}

fn key_id(key: &[u8; 32]) -> String {
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_remote::RemoteStream;
    use std::net::TcpListener;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn a_probe_is_never_cancelled_by_a_setup_or_a_lookup() {
        // A probe on the job token was dropped by every sheet close, so the server stayed on
        // "Checking". Give Probe its own lane; never put it back on Lane::Job.
        assert_eq!(lane(&Request::Probe), Lane::Own);
        assert_eq!(lane(&Request::Hosts), Lane::Lookup);
        assert_eq!(lane(&Request::Cancel), Lane::Job);
    }

    #[test]
    fn ssh_pairing_on_a_closed_port_says_to_open_it() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let expires = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 120;
        let server = Identity::generate().unwrap();
        let offer = PairOffer::new("127.0.0.1".into(), port, server.public(), expires).unwrap();
        let problem = pair_ssh(
            &Identity::generate().unwrap(),
            &offer.to_bootstrap(),
            Err(io::Error::other("no hostname")),
            Err(io::Error::other("no Tailscale")),
            |_| Err(io::Error::other("no SSH login")),
            &hushpen_remote::Resolver::default(),
        )
        .unwrap_err();
        assert!(problem.to_string().contains(&format!("reach port {port}")));
    }

    #[test]
    fn ssh_pairing_on_a_closed_port_pairs_through_the_tunnel_and_saves_the_server_address() {
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        // Stands in for the local end of `ssh -L`.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let tunnel = listener.local_addr().unwrap();
        let server = Identity::generate().unwrap();
        let key = server.public();
        let expires = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 60;
        let mut offer = PairOffer::new("127.0.0.1".into(), closed, key, expires).unwrap();
        offer.open_window("Test SSH host").unwrap();
        let uri = offer.to_bootstrap();
        let worker = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            RemoteStream::accept(
                socket,
                &server,
                &[],
                Some(&mut offer),
                Duration::from_secs(3),
            )
            .unwrap();
        });
        let (address, paired_key, tunneled) = pair_ssh(
            &Identity::generate().unwrap(),
            &uri,
            Err(io::Error::other("no hostname")),
            Err(io::Error::other("no Tailscale")),
            |port| {
                assert_eq!(port, closed);
                Ok(tunnel.to_string())
            },
            &hushpen_remote::Resolver::default(),
        )
        .unwrap();
        assert_eq!(address, format!("127.0.0.1:{closed}"));
        assert_eq!(paired_key, key);
        assert!(tunneled);
        worker.join().unwrap();
    }

    /// Run it again to re-add: the key file keeps this computer's key between runs.
    #[test]
    #[ignore = "Installs host bundles on HUSHPEN_SSH_TEST_HOST and pairs the key in HUSHPEN_SSH_TEST_KEY"]
    fn ssh_setup_pairs_a_real_host() {
        let host = std::env::var("HUSHPEN_SSH_TEST_HOST").unwrap();
        let bundles =
            std::path::PathBuf::from(std::env::var_os("HUSHPEN_SSH_TEST_BUNDLES").unwrap());
        let key_file = std::path::PathBuf::from(std::env::var_os("HUSHPEN_SSH_TEST_KEY").unwrap());
        let identity = match std::fs::read(&key_file) {
            Ok(key) => Identity::from_private(key.try_into().unwrap()).unwrap(),
            Err(_) => {
                let identity = Identity::generate().unwrap();
                std::fs::write(&key_file, identity.private()).unwrap();
                identity
            }
        };
        let stopped = AtomicBool::new(false);
        let source = device_ssh::source(&bundles, env!("CARGO_PKG_VERSION"), || {
            device_ssh::architecture(&host, &stopped)
        })
        .unwrap();
        assert!(matches!(source, device_ssh::Source::Local { .. }));
        let bootstrap = device_ssh::setup(&host, &source, &stopped, |_| {}).unwrap();
        let router = remote_jobs::Router::default();
        let (address, key, tunnel) = pair_ssh(
            &identity,
            &bootstrap,
            device_ssh::hostname(&host, &stopped),
            device_ssh::tailscale(&host, &stopped),
            |port| router.tunnels.address(&host, port),
            &router.resolver,
        )
        .unwrap();
        println!("SSH_PAIRED {address} {} tunnel={tunnel}", key_id(&key));
        let device = paired(
            Device {
                id: key_id(&key),
                name: host.clone(),
                os: Os::Linux,
                serves: Serves {
                    speech: true,
                    cleanup: true,
                },
            },
            address,
            key,
            Transport::Ssh {
                host: host.clone(),
                tunnel,
            },
        );
        // Jobs reconnect with the saved pin and no offer; the health probe takes the same route.
        let ready = |router: &remote_jobs::Router| {
            router.probe(&identity, std::slice::from_ref(&device), &stopped);
            router.snapshot()[&device.device.id].clone()
        };
        router.connect(&identity, &device).unwrap();
        let health = ready(&router);
        println!("SSH_PROBE {:?} {:?} ms", health.status, health.latency_ms);
        assert_eq!(health.status, hushpen_core::remote::Status::Ready);
        // A dropped ssh child restarts on the next use.
        let tunnels = || {
            std::process::Command::new("pgrep")
                .args(["-f", "127.0.0.1:47321 -- "])
                .output()
                .unwrap()
                .stdout
        };
        if tunnel {
            assert!(!tunnels().is_empty());
            std::process::Command::new("pkill")
                .args(["-f", "127.0.0.1:47321 -- "])
                .status()
                .unwrap();
            std::thread::sleep(Duration::from_millis(300));
            router.connect(&identity, &device).unwrap();
            println!("SSH_RECONNECTED");
        }
        // One transcription on the server, when it holds the model named in the environment.
        if let Ok(model) = std::env::var("HUSHPEN_SSH_TEST_MODEL") {
            use hushpen_engine::{EngineClient, EngineLog, JobOutcome, Link, LoadSpec, RemoteSpec};
            let stream = router.connect(&identity, &device).unwrap();
            let client = EngineClient::start_link(
                Link::Remote(RemoteSpec::new(stream, hushpen_remote::WorkerKind::Speech)),
                hushpen_engine::Timing::default(),
                EngineLog::discard(),
            );
            client
                .load_model(LoadSpec {
                    path: model.into(),
                    gpu: false,
                    threads: 4,
                    idle: hushpen_core::idle::Idle::KEEP,
                    keep: false,
                })
                .wait_timeout(Duration::from_secs(120))
                .unwrap()
                .unwrap();
            let wav = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../hushpen-engine/tests/fixtures/speech-short.wav");
            let outcome = client
                .transcribe(hushpen_engine::TranscribeSpec {
                    wav_path: wav,
                    language: Some("en".into()),
                    prompt: None,
                })
                .wait_timeout(Duration::from_secs(120));
            client.shutdown();
            let Some(JobOutcome::Done(done)) = outcome else {
                panic!("remote transcription failed: {outcome:?}");
            };
            println!("SSH_TRANSCRIBED {:?} in {} ms", done.text, done.decode_ms);
        }
        router.tunnels.close_all();
        assert!(tunnels().is_empty(), "no ssh child is left");
    }

    #[test]
    fn ssh_pairing_uses_the_configured_hostname_or_the_original_offer() {
        for (offered_host, hostname) in [
            ("10.0.0.48", Ok("127.0.0.1".to_owned())),
            ("127.0.0.1", Ok("hushpen-no-such-server.invalid".to_owned())),
            (
                "127.0.0.1",
                Err(io::Error::other("SSH config lookup failed.")),
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap();
            let server = Identity::generate().unwrap();
            let client = Identity::generate().unwrap();
            let key = server.public();
            let client_key = client.public();
            let expires = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
                + 60;
            let mut offer =
                PairOffer::new(offered_host.into(), address.port(), key, expires).unwrap();
            offer.open_window("Test SSH host").unwrap();
            let uri = offer.to_bootstrap();
            let worker = std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(8);
                let socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            assert!(
                                Instant::now() < deadline,
                                "SSH pairing never reached the host"
                            );
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(error) => panic!("SSH pairing listener failed: {error}"),
                    }
                };
                let session = RemoteStream::accept(
                    socket,
                    &server,
                    &[],
                    Some(&mut offer),
                    Duration::from_secs(3),
                )
                .unwrap();
                assert_eq!(session.peer_key, client_key);
                assert!(session.paired);
            });
            let (paired_address, paired_key, tunneled) = pair_ssh(
                &client,
                &uri,
                hostname,
                Err(io::Error::other("Tailscale is unavailable.")),
                |_| panic!("a reachable host needs no tunnel"),
                &hushpen_remote::Resolver::default(),
            )
            .unwrap();
            assert_eq!(paired_address, address.to_string());
            assert_eq!(paired_key, key);
            assert!(!tunneled);
            worker.join().unwrap();
        }
    }

    #[test]
    fn cancelled_ssh_address_lookup_does_not_pair_the_original_offer() {
        let client = Identity::generate().unwrap();
        let expires = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 60;
        let offer = PairOffer::new("127.0.0.1".into(), 47321, client.public(), expires).unwrap();
        for cancel_hostname in [true, false] {
            let cancelled = || Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"));
            let (hostname, tailscale) = if cancel_hostname {
                (cancelled(), Ok(String::new()))
            } else {
                (Ok(String::new()), cancelled())
            };
            let problem = pair_ssh(
                &client,
                &offer.to_bootstrap(),
                hostname,
                tailscale,
                |_| panic!("a cancelled lookup opens no tunnel"),
                &hushpen_remote::Resolver::default(),
            )
            .unwrap_err();
            assert_eq!(problem.kind(), io::ErrorKind::Interrupted);
        }
    }
}
