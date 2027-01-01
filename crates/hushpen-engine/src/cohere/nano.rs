//! One persistent, isolated Metal session. No transcript or audio touches disk.
use super::{CancelFlag, EngineError, LoadOptions, Segment, parse};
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
    child: Child,
    input: Arc<Mutex<ChildStdin>>,
    output: BufReader<ChildStdout>,
}

impl Nano {
    pub(super) fn load(path: &Path, options: LoadOptions) -> io::Result<Self> {
        let helper = std::env::current_exe()?.with_file_name("hushpen_nano");
        let mut child = Command::new(helper)
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut engine = Self {
            path: path.to_owned(),
            options,
            input: Arc::new(Mutex::new(child.stdin.take().expect("piped stdin"))),
            output: BufReader::new(child.stdout.take().expect("piped stdout")),
            child,
        };
        let mut ready = [0; 6];
        guarded(&mut engine.child, &CancelFlag::new(), || {
            engine.output.read_exact(&mut ready)
        })?;
        if &ready != b"ready\n" {
            return Err(io::Error::other("invalid Nano greeting"));
        }
        Ok(engine)
    }

    pub(super) fn tick(&self) -> Box<dyn FnMut()> {
        let capture = Capture(Arc::downgrade(&self.input));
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
            (&mut self.output).take(4 << 20).read_line(&mut line)?;
            Ok(())
        })
        .map_err(|e| EngineError::Failed(e.to_string()))?;
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let result = parse(&line)?;
        if !result.0.is_empty() && result.1.is_empty() {
            return Err(EngineError::Failed("missing Nano timestamps".into()));
        }
        Ok(result)
    }

    pub(super) fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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

impl Drop for Nano {
    fn drop(&mut self) {
        self.stop();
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
