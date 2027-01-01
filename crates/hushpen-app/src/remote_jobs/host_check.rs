//! Opt-in end-to-end check. Pipe the JSON offer of a disposable, unshared host
//! containing Nano and S1-mini to this test with --ignored --nocapture.
use super::*;
use hushpen_core::llm_prompt::{Profile, PromptFamily, Target, Tuned, cleanup_prompt};
use hushpen_core::remote::manage::{MemoryState, ModelsReply, ModelsRequest as Request, Networks};
use hushpen_engine::{LlmClient, LlmOutcome, LlmSpec, LlmWork};
use hushpen_remote::{Resolver, models_call};

#[test]
#[ignore = "requires an isolated test host and a fresh pairing offer on stdin"]
fn paired_live_and_shared_inference() {
    let mut input = String::new();
    io::stdin().read_line(&mut input).unwrap();
    let offer: Value = serde_json::from_str(&input).unwrap();
    let resolver = Resolver::default();
    let identity = Identity::generate().unwrap();
    let (address, pin) =
        authenticate_pair(&identity, offer["offer"].as_str().unwrap(), &resolver).unwrap();
    let connect = || {
        RemoteStream::connect(
            address.clone(),
            &identity,
            pin,
            None,
            CONNECT_TIMEOUT,
            &resolver,
        )
        .unwrap()
        .stream
    };
    let call = |req| models_call(connect(), &req).unwrap();
    let share = |req| match call(req) {
        ModelsReply::Share { share } => share,
        ModelsReply::Failed { detail } => panic!("{detail}"),
        _ => panic!("missing share reply"),
    };
    let initial = share(Request::Share);
    assert!(
        !initial.on && initial.people.is_empty(),
        "use a disposable host"
    );
    let link = |kind| Link::Remote(RemoteSpec::new(connect(), kind));
    let engine = EngineClient::start_link(
        link(WorkerKind::Speech),
        Timing::default(),
        EngineLog::discard(),
    );
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hushpen-engine/tests/fixtures/speech-short.wav");
    let mut spec = LlmSpec::new("s1-mini.gguf".into());
    spec.gpu = true;
    let speech = LoadSpec {
        path: "cohere-transcribe-2-nano-q8_0.gguf".into(),
        gpu: true,
        threads: 4,
        idle: spec.idle,
        keep: true,
    };
    engine
        .load_model(speech)
        .wait_timeout(JOB_TIMEOUT)
        .expect("speech timeout")
        .unwrap();
    assert!(engine.status().remote_live);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("live.wav");
    let mut writer = hushpen_audio::session::SessionWriter::create(&path).unwrap();
    let job = engine.transcribe_live(
        TranscribeSpec {
            wav_path: path,
            language: Some("en".into()),
            prompt: None,
        },
        Arc::new(|_| {}),
    );
    let mut reader = hushpen_audio::session::SessionReader::open(&fixture).unwrap();
    let mut pcm = Vec::new();
    loop {
        pcm.clear();
        if reader.read_chunk(&mut pcm).unwrap() == 0 {
            break;
        }
        writer.write(&pcm).unwrap();
        std::thread::sleep(Duration::from_secs_f64(pcm.len() as f64 / 16000.0));
    }
    writer.finalize().unwrap();
    let stop = Instant::now();
    job.finish_live();
    let result = job.wait_timeout(JOB_TIMEOUT).unwrap();
    let after_stop = stop.elapsed();
    engine.shutdown();
    let JobOutcome::Done(done) = result else {
        panic!("speech failed: {result:?}")
    };
    assert!(!done.text.trim().is_empty());
    eprintln!(
        "paired speech {:?} after stop, {}ms compute, {} words",
        after_stop,
        done.decode_ms,
        done.text.split_whitespace().count()
    );
    let client = LlmClient::start_link(
        link(WorkerKind::Cleanup),
        Timing::default(),
        EngineLog::discard(),
    );
    client
        .load_model(spec)
        .wait_timeout(JOB_TIMEOUT)
        .expect("cleanup timeout")
        .unwrap();
    let prompt = cleanup_prompt(
        Target::Local(PromptFamily::S1Mini),
        &Tuned::built_in(Profile::General),
        &[],
    )
    .job_system();
    let started = Instant::now();
    let result = client
        .run(LlmWork::Cleanup {
            system: prompt.clone(),
            user: done.text.clone(),
            max_tokens: 128,
            limit_reply: false,
        })
        .wait_timeout(JOB_TIMEOUT)
        .unwrap();
    let cleanup_elapsed = started.elapsed();
    client.shutdown();
    let LlmOutcome::Done(clean) = result else {
        panic!("cleanup failed: {result:?}")
    };
    assert!(!clean.text.trim().is_empty());
    eprintln!(
        "paired cleanup {:?}, {}ms compute, {} words",
        cleanup_elapsed,
        clean.stats.ms,
        clean.text.split_whitespace().count()
    );
    let ModelsReply::Status { status } = call(Request::Status) else {
        panic!("missing status")
    };
    assert_eq!(status.speech.state, MemoryState::Loaded);
    assert_eq!(status.cleanup.state, MemoryState::Loaded);
    let tail = address.starts_with("100.");
    let networks = Networks {
        home: !tail,
        tailscale: tail,
    };
    let addresses = share(Request::ShareSet { on: true, networks }).urls;
    let mut issued = Vec::new();
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut configs = Vec::new();
        for url in addresses {
            let mut issue = || {
                let name = format!("Integration check {}-{}", std::process::id(), issued.len());
                issued.push(name.clone());
                share(Request::ShareAdd { name }).new_key.unwrap()
            };
            let network = if url.starts_with("https://100.") {
                "tail"
            } else {
                "lan"
            };
            let mut config = Config {
                url,
                model: "nano".into(),
                key: Some(issue()),
                timeout: Duration::from_secs(60),
            };
            // Wait for the listener before timing either series.
            let ready = Instant::now();
            while let Err(failure) = UreqTransport.test_connection(&config) {
                assert!(
                    ready.elapsed() < Duration::from_secs(3),
                    "{network} listener unavailable: {:?}",
                    failure.kind
                );
                std::thread::sleep(Duration::from_millis(100));
            }
            for phase in ["cold", "warm"] {
                let mut times = Vec::new();
                for _ in 0..20 {
                    if phase == "cold" {
                        crate::net::endpoint::forget_connection(&config.url);
                    }
                    let now = Instant::now();
                    UreqTransport.test_connection(&config).unwrap();
                    times.push(now.elapsed());
                }
                times.sort();
                eprintln!(
                    "{network} {phase} median {:?}, p95 {:?}",
                    (times[9] + times[10]) / 2,
                    times[18]
                );
                if phase == "cold" {
                    configs.push(config.clone());
                    config.key = Some(issue());
                }
            }
            {
                let mut file = std::fs::File::open(&fixture).unwrap();
                let bytes = file.metadata().unwrap().len();
                let start = Instant::now();
                let text = UreqTransport
                    .transcribe(&config, &mut file, bytes, Some("en"), None)
                    .unwrap();
                assert!(!text.trim().is_empty());
                let decoded = Instant::now();
                let reply = UreqTransport
                    .complete(
                        &Config {
                            model: "s1-mini".into(),
                            ..config.clone()
                        },
                        &prompt,
                        &text,
                        128,
                    )
                    .unwrap();
                assert!(!reply.trim().is_empty());
                eprintln!(
                    "{network} shared speech {:?}, cleanup {:?}",
                    decoded - start,
                    decoded.elapsed()
                );
            }
            configs.push(config);
        }
        assert!(!configs.is_empty());
        configs
    }));
    for name in issued {
        share(Request::ShareRevoke { name });
    }
    let revoked = run.as_ref().is_ok_and(|configs| {
        configs
            .iter()
            .all(|c| matches!(UreqTransport.test_connection(c), Err(e) if e.kind == crate::net::endpoint::Kind::Status(401)))
    });
    let after = share(Request::ShareSet {
        on: false,
        networks: initial.networks,
    });
    assert!(!after.on && after.people.is_empty());
    if let Err(err) = run {
        std::panic::resume_unwind(err);
    }
    assert!(revoked);
}
