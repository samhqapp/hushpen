use super::*;
use std::process::ExitCode;

/// The sound of the test on the Agents page.
const SAMPLE: &[u8] = include_bytes!("../../../../hushpen-engine/tests/fixtures/speech-short.wav");

pub struct TestResult {
    pub answer: String,
    pub ms: u64,
}
pub fn test() -> Result<(), String> {
    let a = current(|s| s.access.clone())?;
    call(&a, "health", vec![], "", "Hushpen test", None).map(|_| ())
}
pub fn test_part(part: &str) -> Result<TestResult, String> {
    let start = Instant::now();
    let a = current(|s| s.access.clone())?;
    let value = match part {
        "transcribe" => upload(&a, SAMPLE, "wav", "Hushpen test", None)?,
        "clean" => submit(
            &a,
            part,
            json!({"input":"um i think  we should uh meet tomorrow."}),
            "Hushpen test",
            None,
        )?,
        "speak" => submit(
            &a,
            part,
            json!({"input":"Hello, this is Hushpen."}),
            "Hushpen test",
            None,
        )?,
        "ask" => submit(
            &a,
            part,
            json!({"input":"What would you like to say?"}),
            "Hushpen test",
            None,
        )?,
        "history" => submit(&a, part, json!({"count":true}), "Hushpen test", None)?,
        _ => return Err(BAD.1.into()),
    };
    let answer = match part {
        "history" => format!("{} rows", value["count"]),
        "speak" => "Played aloud.".into(),
        _ => value["text"].as_str().unwrap_or_default().into(),
    };
    Ok(TestResult {
        answer,
        ms: start.elapsed().as_millis() as u64,
    })
}
fn submit(
    a: &Access,
    part: &str,
    body: Value,
    agent: &str,
    live: Option<&Path>,
) -> Result<Value, String> {
    call(
        a,
        part,
        body.to_string().into_bytes(),
        "application/json",
        agent,
        live,
    )
}
fn upload(
    a: &Access,
    bytes: &[u8],
    ext: &str,
    agent: &str,
    live: Option<&Path>,
) -> Result<Value, String> {
    let boundary = random()?;
    let mut data=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.{ext}\"\r\n\r\n").into_bytes();
    data.extend_from_slice(bytes);
    data.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    call(
        a,
        "transcribe",
        data,
        &format!("multipart/form-data; boundary={boundary}"),
        agent,
        live,
    )
}
fn call(
    a: &Access,
    part: &str,
    body: Vec<u8>,
    kind: &str,
    agent: &str,
    live: Option<&Path>,
) -> Result<Value, String> {
    let route = match part {
        "health" => "GET /health",
        "transcribe" => "POST /v1/audio/transcriptions",
        "speak" => "POST /v1/audio/speech",
        "clean" => "POST /v1/clean",
        "ask" => "POST /v1/ask",
        "history" => "POST /v1/history",
        _ => return Err(BAD.1.into()),
    };
    // Never follow redirects, proxy settings or a URL read from disk. Verify
    // the app still owns its listener after connecting, before sending data.
    let mut socket = TcpStream::connect_timeout(
        &(Ipv4Addr::LOCALHOST, a.port).into(),
        Duration::from_secs(2),
    )
    .map_err(|_| OFF)?;
    if let Some(path) = live {
        let file = fs::File::options()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|_| OFF)?;
        if !matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)) {
            return Err(OFF.into());
        }
    }
    socket
        .set_read_timeout(Some(Duration::from_secs(320)))
        .map_err(|_| OFF)?;
    socket
        .set_write_timeout(Some(Duration::from_secs(15)))
        .map_err(|_| OFF)?;
    write!(socket,"{route} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nUser-Agent: {agent}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",a.port,a.key,body.len()).and_then(|_|socket.write_all(&body)).map_err(|_|OFF)?;
    let mut bytes = Vec::new();
    socket
        .take(32 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|_| OFF)?;
    let split = bytes.windows(4).position(|w| w == b"\r\n\r\n").ok_or(OFF)?;
    let data = &bytes[split + 4..];
    if part == "speak" && data.starts_with(b"RIFF") {
        let mut reader = hound::WavReader::new(data).map_err(|_| OFF)?;
        let samples = reader
            .samples::<i16>()
            .map(|s| s.map(|n| n as f32 / 32768.))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| OFF)?;
        jobs::play(samples, &Default::default()).map_err(|e| e.1)?;
        return Ok(json!({"ok":true}));
    }
    let value: Value = serde_json::from_slice(data).map_err(|_| OFF)?;
    if let Some(error) = value["error"]["message"].as_str() {
        return Err(error.into());
    }
    Ok(value)
}
pub fn command(name: &str, mut args: Vec<String>) -> ExitCode {
    #[cfg(all(windows, not(debug_assertions)))]
    hushpen_platform::start_error::attach_parent_console();
    let json = args.iter().any(|a| a == "--json");
    args.retain(|a| a != "--json");
    match execute(name, args) {
        Ok(v) => {
            if !json && let Some(text) = v["text"].as_str() {
                println!("{text}")
            } else if json || name == "history" {
                println!("{v}")
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            if json {
                println!("{}", json!({"error":{"message":message}}))
            } else {
                eprintln!("{message}")
            }
            ExitCode::FAILURE
        }
    }
}
/// The name that a skill gives in front of the rest, as in `--agent "Claude Code"`. The list of
/// requests shows it. It goes into a header, so only a plain name gets through.
fn take_agent(args: &mut Vec<String>) -> Result<String, String> {
    if args.first().is_none_or(|arg| arg != "--agent") {
        return Ok("Hushpen CLI".into());
    }
    let name = args.drain(..args.len().min(2)).nth(1).unwrap_or_default();
    if !is_agent_name(&name) {
        return Err("Use a short plain name after --agent.".into());
    }
    Ok(name)
}
#[cfg(test)]
#[test]
fn agents_command_takes_a_plain_name() {
    let take = |args: &[&str]| {
        let mut args = args.iter().map(|arg| arg.to_string()).collect();
        take_agent(&mut args).map(|name| (name, args.join(" ")))
    };
    let named = |name: &str, rest: &str| Ok((name.to_owned(), rest.to_owned()));
    assert_eq!(
        take(&["--agent", "Claude Code", "a b"]),
        named("Claude Code", "a b")
    );
    assert_eq!(
        take(&["say", "--agent"]),
        named("Hushpen CLI", "say --agent")
    );
    assert_eq!(take(&[]), named("Hushpen CLI", ""));
    for bad in ["", " ", "a\r\nHost: b", "a/b"] {
        assert!(take(&["--agent", bad]).is_err());
    }
    assert!(take(&["--agent"]).is_err());
}
fn execute(name: &str, mut args: Vec<String>) -> Result<Value, String> {
    let agent = &take_agent(&mut args)?;
    let root = hushpen_store::data_dir::resolve_effective_from_env().map_err(|_| OFF)?;
    let file = root.join("config/agents.access");
    let access = Access::read(&file).ok_or(OFF)?;
    let live = file.with_extension("live");
    let owner = fs::File::options()
        .read(true)
        .write(true)
        .open(&live)
        .map_err(|_| OFF)?;
    if !matches!(owner.try_lock(), Err(fs::TryLockError::WouldBlock)) {
        return Err(OFF.into());
    }
    if name == "transcribe" {
        let [path] = args.as_slice() else {
            return Err("Use hushpen transcribe FILE.".into());
        };
        // What the Agents page copies, so it works as it is, with no file of the user.
        if path == "--sample" {
            return upload(&access, SAMPLE, "wav", agent, Some(&live));
        }
        let path = Path::new(path);
        if !path.is_file() {
            return Err("Choose a readable audio file.".into());
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("wav");
        if !ext.bytes().all(|b| b.is_ascii_alphanumeric()) || ext.len() > 8 {
            return Err(BAD.1.into());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|f| f.take(MAX_AUDIO as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| "Could not read the audio file.")?;
        if bytes.len() > MAX_AUDIO {
            return Err(TOO_BIG.1.into());
        }
        return upload(&access, &bytes, ext, agent, Some(&live));
    }
    let mut input = args.join(" ");
    if input.is_empty() && matches!(name, "clean" | "ask" | "speak" | "history") {
        io::stdin()
            .take(MAX_TEXT as u64 + 1)
            .read_to_string(&mut input)
            .map_err(|_| BAD.1)?;
    }
    if input.len() > MAX_TEXT {
        return Err(TOO_BIG.1.into());
    }
    let body = if name == "history" {
        json!({"query":input})
    } else {
        json!({"input":input})
    };
    submit(&access, name, body, agent, Some(&live))
}
