//! Reads the voices out of a recorded track. A long meeting is never in memory at once.
//!
//! A downloaded speaker model tells who speaks when, in a `hushpen-tts` process of its own: its
//! library brings another copy of ggml than the speech engine, so the app cannot hold it. Without
//! the model, and when it fails, the voices are compared by their sound.

use crate::worker_bin::worker_path;
use hound::WavReader;
use hushpen_core::speakers::{
    LIBRARY, RATE, Span, SpeechFinder, Turn, diarize, voice_print::VoicePrint,
};
use std::fs::File;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// The longest silence of the model's process before it counts as stuck. It writes a line a few
/// times a second once the model is loaded.
const STALL: Duration = Duration::from_secs(60);
/// How often a cancel is looked for while the model works.
const LOOK_EVERY: Duration = Duration::from_millis(200);

/// The speaker model and the program that runs it.
pub struct SpeakerModel {
    program: PathBuf,
    model: PathBuf,
}

fn worker() -> PathBuf {
    worker_path("hushpen-tts", "HUSHPEN_TTS_BIN")
}

impl SpeakerModel {
    pub fn new(model: PathBuf) -> Self {
        Self {
            program: worker(),
            model,
        }
    }

    /// Who speaks when in the whole track; nobody after a stop.
    fn turns(
        &self,
        track: &Path,
        stop: &dyn Fn() -> bool,
        stall: Duration,
    ) -> Result<Vec<Turn>, String> {
        let mut command = Command::new(&self.program);
        command
            .arg("--speakers")
            .arg(&self.model)
            .arg(track)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            // CREATE_NO_WINDOW: a worker of the windowless app opens no console window.
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("it did not start: {error}"))?;
        let heard = listen(&mut child, stop, stall);
        if !matches!(heard, Ok(Some(_))) {
            let _ = child.kill();
        }
        let _ = child.wait();
        heard.map(Option::unwrap_or_default)
    }
}

/// Reads the answer of the model's process. `None` after a stop.
fn listen(
    child: &mut Child,
    stop: &dyn Fn() -> bool,
    stall: Duration,
) -> Result<Option<Vec<Turn>>, String> {
    let output = child.stdout.take().ok_or("it has no output")?;
    let (send, lines) = mpsc::channel();
    std::thread::Builder::new()
        .name("hushpen-speakers".into())
        .spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        })
        .map_err(|error| error.to_string())?;
    let mut turns = Vec::new();
    let mut last = Instant::now();
    loop {
        if stop() {
            return Ok(None);
        }
        match lines.recv_timeout(LOOK_EVERY) {
            Ok(line) if line == "done" => return Ok(Some(turns)),
            Ok(line) => {
                if let Some(why) = line.strip_prefix("error ") {
                    return Err(why.to_owned());
                }
                turns.extend(Turn::from_line(&line));
                last = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) if last.elapsed() < stall => {}
            Err(RecvTimeoutError::Timeout) => return Err("it stopped answering".into()),
            Err(RecvTimeoutError::Disconnected) => return Err("it ended early".into()),
        }
    }
}

/// Whether this install can run a speaker model: its library is beside the worker, and on Windows
/// the Visual C++ runtime that the library needs is installed.
pub fn speaker_library() -> bool {
    let worker = worker();
    let Some(beside) = worker.parent() else {
        return false;
    };
    let mut folders = vec![beside.to_owned()];
    if cfg!(target_os = "macos") {
        folders.push(beside.join("../Frameworks"));
    }
    #[cfg(debug_assertions)]
    folders.extend(std::env::var_os("HUSHPEN_TTS_RUNTIME_DIR").map(PathBuf::from));
    let runtime = || {
        let system = std::env::var_os("SystemRoot").map(PathBuf::from);
        ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"]
            .iter()
            .all(|name| {
                system
                    .as_ref()
                    .is_some_and(|root| root.join("System32").join(name).is_file())
            })
    };
    folders.iter().any(|folder| folder.join(LIBRARY).is_file()) && (!cfg!(windows) || runtime())
}

/// Samples read at once: one second.
const BLOCK: usize = RATE as usize;

type Track = WavReader<BufReader<File>>;

fn open(path: &Path) -> Result<Track, hound::Error> {
    let track = WavReader::open(path)?;
    let spec = track.spec();
    if spec.sample_rate != RATE || spec.channels != 1 || spec.bits_per_sample != 16 {
        return Err(hound::Error::Unsupported);
    }
    Ok(track)
}

fn samples(track: &mut Track, count: usize) -> Vec<f32> {
    track
        .samples::<i16>()
        .take(count)
        .map_while(Result::ok)
        .map(|sample| f32::from(sample) / 32_768.0)
        .collect()
}

fn piece(track: &mut Track, span: Span) -> Vec<f32> {
    let at = |ms: u64| ms * u64::from(RATE) / 1_000;
    let start = u32::try_from(at(span.start_ms)).unwrap_or(u32::MAX);
    if start >= track.duration() || track.seek(start).is_err() {
        return Vec::new();
    }
    samples(track, at(span.len_ms()) as usize)
}

/// The parts of a track with speech.
pub fn speech(path: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<Span>, hound::Error> {
    let mut track = open(path)?;
    let mut finder = SpeechFinder::default();
    loop {
        let block = samples(&mut track, BLOCK);
        if block.is_empty() || stop() {
            break;
        }
        finder.push(&block);
    }
    Ok(finder.finish())
}

/// The longest stretch that is written down at once. A dictation waits for one stretch at most,
/// not for the whole meeting.
const STRETCH_MS: u64 = 60_000;
/// A longer silence is skipped, which is faster and gives a model nothing to make up.
const SILENCE_MS: u64 = 5_000;
/// Sound kept around a stretch, so no word loses its first or last sound.
const EDGE_MS: u64 = 250;

/// Cuts a track at its pauses. Talk without any pause is cut at the full length.
pub fn stretches(speech: &[Span]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for span in speech {
        let mut rest = *span;
        while rest.len_ms() > STRETCH_MS {
            let cut = rest.start_ms + STRETCH_MS;
            out.push(Span::new(rest.start_ms, cut));
            rest.start_ms = cut;
        }
        match out.last_mut() {
            Some(last)
                if rest.start_ms - last.end_ms <= SILENCE_MS
                    && rest.end_ms - last.start_ms <= STRETCH_MS =>
            {
                last.end_ms = rest.end_ms;
            }
            _ => out.push(rest),
        }
    }
    for at in 0..out.len() {
        let before = at.checked_sub(1).map_or(0, |before| out[before].end_ms);
        out[at].start_ms = out[at].start_ms.saturating_sub(EDGE_MS).max(before);
        let after = out.get(at + 1).map_or(u64::MAX, |after| after.start_ms);
        out[at].end_ms = (out[at].end_ms + EDGE_MS).min(after);
    }
    out
}

/// Copies one stretch of a track into its own file.
pub fn copy(from: &Path, span: Span, to: &Path) -> Result<(), hound::Error> {
    let mut track = open(from)?;
    let mut out = hound::WavWriter::create(to, track.spec())?;
    let at = |ms: u64| u32::try_from(ms * u64::from(RATE) / 1_000).unwrap_or(u32::MAX);
    track.seek(at(span.start_ms).min(track.duration()))?;
    for sample in track.samples::<i16>().take(at(span.len_ms()) as usize) {
        out.write_sample(sample?)?;
    }
    out.finalize()
}

/// Who speaks when: by the speaker model where there is one, and else, or when it fails, by the
/// sound of the voices. A stopped search finds nobody.
pub fn who(
    model: Option<&SpeakerModel>,
    path: &Path,
    speech: &[Span],
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Turn>, hound::Error> {
    if let Some(model) = model.filter(|_| !speech.is_empty()) {
        match model.turns(path, stop, STALL) {
            Ok(turns) if !turns.is_empty() => return Ok(turns),
            Ok(_) => {}
            Err(why) => log::warn!("the speaker model failed, so the voices are compared: {why}"),
        }
    }
    turns(path, speech, stop)
}

/// Who speaks when by the sound of the voices. `stop` is asked between the pieces.
fn turns(path: &Path, speech: &[Span], stop: &dyn Fn() -> bool) -> Result<Vec<Turn>, hound::Error> {
    let mut track = open(path)?;
    let sound = |span| {
        if stop() {
            Vec::new()
        } else {
            piece(&mut track, span)
        }
    };
    let turns = diarize(speech, sound, &mut VoicePrint::default());
    Ok(if stop() { Vec::new() } else { turns })
}

/// Tells which of two tracks is louder in a span.
pub struct Loudness {
    you: Track,
    them: Track,
}

impl Loudness {
    pub fn open(you: &Path, them: &Path) -> Result<Self, hound::Error> {
        Ok(Self {
            you: open(you)?,
            them: open(them)?,
        })
    }

    pub fn them(&mut self, span: Span) -> bool {
        power(&piece(&mut self.them, span)) > power(&piece(&mut self.you, span))
    }
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_is_cut_at_its_pauses_and_long_silence_is_skipped() {
        let speech = [
            Span::new(1_000, 20_000),
            Span::new(21_000, 50_000),
            // Too long to join the first two.
            Span::new(51_000, 70_000),
            // After a long silence.
            Span::new(90_000, 95_000),
        ];
        assert_eq!(
            stretches(&speech),
            [
                Span::new(750, 50_250),
                Span::new(50_750, 70_250),
                Span::new(89_750, 95_250)
            ]
        );
        assert_eq!(stretches(&[]), []);
    }

    #[test]
    fn talk_without_a_pause_is_cut_without_a_gap_or_an_overlap() {
        let cut = stretches(&[Span::new(0, 150_000)]);
        assert_eq!(
            cut,
            [
                Span::new(0, 60_000),
                Span::new(60_000, 120_000),
                Span::new(120_000, 150_250)
            ]
        );
    }

    /// A model process that is a shell script.
    #[cfg(unix)]
    fn model(dir: &Path, script: &str) -> SpeakerModel {
        use std::os::unix::fs::PermissionsExt as _;
        let program = dir.join("speakers.sh");
        std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        SpeakerModel {
            program,
            model: dir.join("model.gguf"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_model_tells_the_turns_and_any_failure_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let (dir, go) = (dir.path(), || false);
        let turns = |script: &str| model(dir, script).turns(dir, &go, Duration::from_millis(500));
        let said = turns(
            "echo load_backend: a library talks; echo step 0.5; \
             echo turn 0 900 0; echo turn 900 2000 1; echo done",
        );
        assert_eq!(
            said.unwrap(),
            [
                Turn {
                    span: Span::new(0, 900),
                    speaker: 0
                },
                Turn {
                    span: Span::new(900, 2_000),
                    speaker: 1
                }
            ]
        );
        assert_eq!(
            turns("echo error no library; exit 1").unwrap_err(),
            "no library"
        );
        assert_eq!(
            turns("echo turn 0 900 0; exit 134").unwrap_err(),
            "it ended early"
        );
        assert_eq!(turns("exec sleep 30").unwrap_err(), "it stopped answering");
    }

    #[cfg(unix)]
    #[test]
    fn a_stop_ends_the_model_and_a_broken_model_leaves_the_voices_compared() {
        let dir = tempfile::tempdir().unwrap();
        let slow = model(dir.path(), "exec sleep 30");
        let started = Instant::now();
        assert_eq!(slow.turns(dir.path(), &|| true, STALL).unwrap(), []);
        assert!(started.elapsed() < Duration::from_secs(10));

        let track = dir.path().join("a.wav");
        hushpen_audio::write_wav(&track, RATE, &vec![0.1; 32_000]).unwrap();
        let speech = [Span::new(0, 2_000)];
        let compared = turns(&track, &speech, &|| false).unwrap();
        assert!(!compared.is_empty());
        for broken in [
            model(dir.path(), "exit 1"),
            model(dir.path(), "echo done"),
            SpeakerModel {
                program: dir.path().join("none"),
                model: track.clone(),
            },
        ] {
            let found = who(Some(&broken), &track, &speech, &|| false).unwrap();
            assert_eq!(found, compared);
        }
    }

    #[test]
    fn a_stretch_is_copied_sample_for_sample() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        let samples: Vec<f32> = (0..32_000).map(|n| (n % 100) as f32 / 200.0).collect();
        hushpen_audio::write_wav(&from, RATE, &samples).unwrap();
        copy(&from, Span::new(500, 1_500), &to).unwrap();
        let whole = piece(&mut open(&from).unwrap(), Span::new(500, 1_500));
        assert_eq!(whole.len(), 16_000);
        assert_eq!(piece(&mut open(&to).unwrap(), Span::new(0, 5_000)), whole);
        // Past the end there is nothing, and that is no error.
        copy(&from, Span::new(9_000, 9_500), &to).unwrap();
        assert_eq!(open(&to).unwrap().duration(), 0);
    }
}
