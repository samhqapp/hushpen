//! One persistent, isolated Metal session. No transcript or audio touches disk.
use super::{CancelFlag, EngineError, LoadOptions, Segment, Standard, parse};
use std::ffi::CStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

fn supported(system: &str) -> bool {
    let mut lines = system.lines();
    let version = lines
        .next()
        .and_then(|v| v.split('.').next()?.parse::<u32>().ok());
    let chip = lines.next().and_then(|name| name.strip_prefix("Apple "));
    version.is_some_and(|v| v >= 26)
        && matches!(
            chip.and_then(|name| name.split_whitespace().next()),
            Some("M3" | "M4" | "M5")
        )
}

pub(super) fn eligible(path: &Path, gpu: bool) -> bool {
    gpu && path
        .file_name()
        .is_some_and(|s| s == "cohere-transcribe-2-nano-q8_0.gguf")
        && Command::new("/usr/sbin/sysctl")
            .args(["-n", "kern.osproductversion", "machdep.cpu.brand_string"])
            .output()
            .is_ok_and(|out| {
                out.status.success() && supported(&String::from_utf8_lossy(&out.stdout))
            })
}

pub(crate) struct Nano {
    pub(super) path: PathBuf,
    pub(super) options: LoadOptions,
    helper: PathBuf,
    cache: PathBuf,
    // Release ggml's Metal resources before waiting for a busy helper to exit.
    pub(super) standby: Option<Standard>,
    session: Option<Session>,
    live_standby: Arc<()>,
}

struct Session {
    child: Child,
    input: Arc<Mutex<ChildStdin>>,
    output: Option<BufReader<ChildStdout>>,
    greeting: Option<std::thread::JoinHandle<io::Result<BufReader<ChildStdout>>>>,
}

// SAFETY: the C++ handle owns its context and result. Only the loader
// touches it before transfer and the receiving engine has exclusive use.
struct Loaded(Standard);
unsafe impl Send for Loaded {}

impl Nano {
    pub(super) fn load(path: &Path, options: LoadOptions) -> io::Result<Self> {
        let helper = std::env::current_exe()?.with_file_name("hushpen_nano");
        let cache = hushpen_store::nano_cache::folder(&hushpen_store::data_dir::resolve_from_env())
            .join(
                "nano_v1_190d17c4cc5eb57cea55d4b8dae41ec1c033c6f7e8a7bd1efcd526d0cc4e9037.packed",
            );
        let mut engine = Self {
            path: path.to_owned(),
            options,
            helper,
            cache,
            session: None,
            standby: None,
            live_standby: Arc::new(()),
        };
        let cold = !engine.cache.is_file();
        if cold {
            // Compiling the standard Metal kernels can take longer than
            // repacking Nano. Neither loader may hold up the other.
            let (tx, rx) = mpsc::channel();
            engine.start(Some(tx.clone()))?;
            let path = path.to_owned();
            std::thread::Builder::new()
                .name("nano-standby".into())
                .spawn(move || {
                    if let Ok(model) = Standard::load(&path, options) {
                        let _ = tx.send(Some(Loaded(model)));
                    }
                })?;
            if let Ok(Some(Loaded(model))) = rx.recv_timeout(Duration::from_secs(60)) {
                engine.standby = Some(model);
                return Ok(engine);
            }
        } else {
            engine.restart()?;
        }
        engine.session.as_mut().unwrap().ready(&CancelFlag::new())?;
        Ok(engine)
    }

    fn restart(&mut self) -> io::Result<()> {
        self.start(None)
    }

    fn start(&mut self, notify: Option<mpsc::Sender<Option<Loaded>>>) -> io::Result<()> {
        self.stop();
        let mut child = Command::new(&self.helper)
            .arg(&self.path)
            .arg(&self.cache)
            .arg(std::process::id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut output = BufReader::new(child.stdout.take().expect("piped stdout"));
        let greeting = std::thread::spawn(move || {
            let mut ready = [0; 6];
            output.read_exact(&mut ready)?;
            if &ready != b"ready\n" {
                return Err(io::Error::other("invalid Nano greeting"));
            }
            if let Some(tx) = notify {
                let _ = tx.send(None);
            }
            Ok(output)
        });
        self.session = Some(Session {
            input: Arc::new(Mutex::new(child.stdin.take().expect("piped stdin"))),
            output: None,
            greeting: Some(greeting),
            child,
        });
        Ok(())
    }

    fn preparing(&self) -> bool {
        self.standby.is_some()
            && self
                .session
                .as_ref()
                .and_then(|s| s.greeting.as_ref())
                .is_some_and(|g| !g.is_finished())
    }

    pub(super) fn use_standby(&mut self) -> bool {
        if self.preparing() || Arc::strong_count(&self.live_standby) > 1 {
            return true;
        }
        self.standby = None;
        false
    }

    pub(super) fn tick(&self) -> Box<dyn FnMut()> {
        // The server holds this closure across all eager parts of a recording.
        if self.preparing() {
            let pin = self.live_standby.clone();
            return Box::new(move || {
                let _ = &pin;
            });
        }
        let Some(session) = &self.session else {
            return Box::new(|| {});
        };
        let capture = Capture(Arc::downgrade(&session.input));
        capture.signal(1);
        let mut last = Instant::now();
        Box::new(move || {
            if last.elapsed() >= Duration::from_millis(200) {
                capture.signal(0);
                last = Instant::now();
            }
        })
    }

    pub(super) fn decode(
        &mut self,
        pcm: &[f32],
        lang: &CStr,
        cancel: &CancelFlag,
    ) -> Result<(String, Vec<Segment>), EngineError> {
        for attempt in 0..2 {
            let result = self
                .session
                .as_mut()
                .ok_or_else(|| EngineError::Failed("missing Nano helper".into()))
                .and_then(|session| session.decode(pcm, lang, cancel));
            if cancel.is_cancelled() {
                if let Err(err) = self.restart() {
                    eprintln!("engine: Nano restart after cancellation failed ({err})");
                }
                return Err(EngineError::Cancelled);
            }
            match result {
                Err(err) if attempt == 0 => {
                    eprintln!("engine: Nano failed ({err}), restarting helper");
                    self.restart()
                        .map_err(|e| EngineError::Failed(e.to_string()))?;
                }
                _ => return result,
            }
        }
        unreachable!()
    }

    pub(super) fn stop(&mut self) {
        self.session = None;
    }
}

impl Session {
    fn ready(&mut self, cancel: &CancelFlag) -> io::Result<()> {
        if let Some(greeting) = self.greeting.take() {
            guarded(&mut self.child, cancel, || {
                self.output = Some(
                    greeting
                        .join()
                        .map_err(|_| io::Error::other("Nano greeting"))??,
                );
                Ok(())
            })?;
        }
        Ok(())
    }

    fn decode(
        &mut self,
        pcm: &[f32],
        lang: &CStr,
        cancel: &CancelFlag,
    ) -> Result<(String, Vec<Segment>), EngineError> {
        self.ready(cancel)
            .map_err(|e| EngineError::Failed(e.to_string()))?;
        let mut request = [0; 8];
        request[..4].copy_from_slice(&(pcm.len() as u32).to_le_bytes());
        let code = if lang.is_empty() {
            b"auto".as_slice()
        } else {
            lang.to_bytes()
        };
        request[4..4 + code.len()].copy_from_slice(code);
        let mut line = String::new();
        guarded(&mut self.child, cancel, || {
            let mut writer = self
                .input
                .lock()
                .map_err(|_| io::Error::other("Nano pipe"))?;
            writer.write_all(&request)?;
            // SAFETY: f32 has no padding and the borrowed samples outlive the write.
            let bytes = unsafe {
                std::slice::from_raw_parts(pcm.as_ptr().cast(), std::mem::size_of_val(pcm))
            };
            writer.write_all(bytes)?;
            self.output
                .as_mut()
                .expect("ready")
                .take(4 << 20)
                .read_line(&mut line)?;
            Ok(())
        })
        .map_err(|e| EngineError::Failed(e.to_string()))?;
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        parse(&line, pcm.len())
    }
}

// Empty frames carry the microphone lifetime, including early returns and
// cancellation. A stopped helper is handled by the next decode's retry.
struct Capture(std::sync::Weak<Mutex<ChildStdin>>);

impl Capture {
    fn signal(&self, event: u8) {
        if let Some(pipe) = self.0.upgrade()
            && let Ok(mut writer) = pipe.try_lock()
        {
            let _ = writer.write_all(&[0, 0, 0, 0, event, 0, 0, 0]);
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.signal(2);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// A blocked pipe must also wake up when the user cancels or the GPU hangs.
fn guarded(
    child: &mut Child,
    cancel: &CancelFlag,
    work: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    std::thread::scope(|scope| {
        let (done, wait) = mpsc::channel::<()>();
        scope.spawn(move || {
            let start = Instant::now();
            while matches!(
                wait.recv_timeout(Duration::from_millis(10)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                if cancel.is_cancelled() || start.elapsed() > Duration::from_secs(60) {
                    let _ = child.kill();
                    break;
                }
            }
        });
        let result = work();
        drop(done);
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_joins_chinese_and_japanese_without_spaces() {
        let source = include_str!("../../../../vendor/cohere_metal/spacing.swift");
        let cases = r#"
            precondition(WordTimes.joinChunks(["你", "好"], "auto") == "你好")
            precondition(WordTimes.joinChunks(["a", "かな"], "auto") == "aかな")
            precondition(WordTimes.joinChunks(["one", "", "two"], "auto") == "one two")
            precondition(WordTimes.joinChunks(["a", "b"], "ja") == "ab")
        "#;
        let mut swift = Command::new("xcrun")
            .args(["swift", "-"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        swift
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{source}\n{cases}").as_bytes())
            .unwrap();
        assert!(swift.wait().unwrap().success());
    }

    #[test]
    fn only_known_macs_with_metal_four() {
        for chip in ["M3", "M4 Pro", "M5 Max"] {
            assert!(supported(&format!("26.0\nApple {chip}\n")));
        }
        for system in [
            "15.6\nApple M4",
            "26\nApple M1",
            "26\nApple M2 Max",
            "27\nApple M6",
            "27\nApple M30",
            "",
        ] {
            assert!(!supported(system));
        }
        assert!(!eligible(Path::new("cohere-transcribe-2-q4_k.gguf"), true));
        assert!(!eligible(
            Path::new("cohere-transcribe-2-nano-q8_0.gguf"),
            false
        ));
    }

    #[test]
    fn catalog_languages_have_verbatim_prompts() {
        let index: serde_json::Value =
            serde_json::from_str(include_str!("../../../../vendor/cohere_metal/index.json"))
                .unwrap();
        for lang in hushpen_core::catalog::COHERE_LANGUAGES
            .into_iter()
            .chain(["auto"])
        {
            assert!(lang.len() <= 4);
            assert!(
                index["config"]["prompts"][lang]["verbatim"].is_array(),
                "{lang}"
            );
        }
    }

    #[test]
    fn cancel_restarts_nano_before_the_next_decode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("helper.sh");
        std::fs::write(
            &path,
            r#"if mkdir "$1" 2>/dev/null; then
    echo ready
    read -r blocked
else
    echo ready
    dd bs=12 count=1 of=/dev/null 2>/dev/null
    echo '{"text":"next","words":[{"word":"next","start":0,"end":1}]}'
fi
"#,
        )
        .unwrap();
        let mut engine = Nano {
            path,
            helper: "/bin/sh".into(),
            cache: dir.path().join("started"),
            options: LoadOptions {
                gpu: true,
                threads: 1,
            },
            standby: None,
            session: None,
            live_standby: Arc::new(()),
        };
        engine.restart().unwrap();
        engine
            .session
            .as_mut()
            .unwrap()
            .ready(&CancelFlag::new())
            .unwrap();
        let first = engine.session.as_ref().unwrap().child.id();
        let cancel = CancelFlag::new();
        cancel.cancel();
        assert!(matches!(
            engine.decode(&[0.0], c"en", &cancel),
            Err(EngineError::Cancelled)
        ));
        let second = engine.session.as_ref().unwrap().child.id();
        assert_ne!(first, second);
        assert_eq!(
            engine.decode(&[0.0], c"en", &CancelFlag::new()).unwrap().0,
            "next"
        );
        assert_eq!(second, engine.session.as_ref().unwrap().child.id());
    }

    #[test]
    fn cancel_interrupts_a_blocked_read() {
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = child.stdout.take().unwrap();
        let cancel = CancelFlag::new();
        cancel.cancel();
        let result = guarded(&mut child, &cancel, || output.read_exact(&mut [0]));
        assert!(result.is_err());
        assert!(!child.wait().unwrap().success());
    }

    #[test]
    fn ready_helper_does_not_wait_for_standby() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ready.sh");
        std::fs::write(&path, "echo ready\nread -r request\n").unwrap();
        let mut engine = Nano {
            path,
            helper: "/bin/sh".into(),
            cache: dir.path().join("cache"),
            options: LoadOptions {
                gpu: true,
                threads: 1,
            },
            standby: None,
            session: None,
            live_standby: Arc::new(()),
        };
        let (tx, rx) = mpsc::channel();
        engine.start(Some(tx.clone())).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(2)), Ok(None)));
        engine
            .session
            .as_mut()
            .unwrap()
            .ready(&CancelFlag::new())
            .unwrap();
        assert!(!engine.use_standby());
    }

    #[test]
    fn microphone_scope_ends_on_drop() {
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = Arc::new(Mutex::new(child.stdin.take().unwrap()));
        let capture = Capture(Arc::downgrade(&input));
        capture.signal(1);
        capture.signal(0);
        drop(capture);
        drop(input);
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.stdout.len(), 24);
        assert_eq!(
            [result.stdout[4], result.stdout[12], result.stdout[20]],
            [1, 0, 2]
        );
    }
}
