//! The small, bundled Silero model and conservative speech boundaries.

use std::path::{Path, PathBuf};

use whisper_rs::WhisperVadParams;

use crate::EngineError;

const MODEL: &str = hushpen_core::catalog::VAD_FILE;

fn candidates(exe_dir: &Path) -> [PathBuf; 3] {
    [
        exe_dir.join(MODEL),
        exe_dir.join("../Resources").join(MODEL),
        exe_dir.join("../lib/hushpen").join(MODEL),
    ]
}

fn locate(exe_dir: &Path) -> Option<PathBuf> {
    candidates(exe_dir).into_iter().find(|path| path.is_file())
}

pub fn model_path() -> Result<String, EngineError> {
    let exe = std::env::current_exe().map_err(|e| EngineError::LoadFailed(e.to_string()))?;
    let mut path = exe.parent().and_then(locate);
    // Cargo runs and tests do not have a package resource folder.
    if cfg!(debug_assertions) && path.is_none() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(MODEL);
        path = source.is_file().then_some(source);
    }
    path.and_then(|path| path.into_os_string().into_string().ok())
        .ok_or_else(|| EngineError::LoadFailed("the bundled speech detector is missing".into()))
}

pub fn explicit_model_path(path: &Path) -> Result<String, EngineError> {
    path.to_str()
        .filter(|_| path.is_file())
        .map(str::to_owned)
        .ok_or_else(|| {
            EngineError::LoadFailed(
                "the supplied speech detector is missing or has an invalid path".into(),
            )
        })
}

/// Level evening with ffmpeg dynaudnorm's published defaults, not tuned on any clip: 500 ms
/// frames, each lifted toward a 0.95 peak by at most 10x (20 dB), smoothed over 31 frames.
const LEVEL_FRAME: usize = 8_000;
const LEVEL_WINDOW: usize = 31;
const LEVEL_PEAK: f32 = 0.95;
const LEVEL_MAX_GAIN: f32 = 10.0;

/// The audio with quiet stretches lifted, for the detector and the model. Silero scores quiet
/// speech (a far or low mic) as silence, so without this whole sentences are never decoded.
/// The 10x cap keeps room noise quiet: noise at -60 dBFS only reaches -40 dBFS.
pub fn even_level(pcm: &[f32]) -> Vec<f32> {
    let mut leveler = Leveler::default();
    leveler.apply(pcm);
    leveler.output
}

/// Reuse the working set across successive checks of a live recording.
#[derive(Default)]
pub(crate) struct Leveler {
    gains: Vec<f32>,
    lowest: Vec<f32>,
    output: Vec<f32>,
}

impl Leveler {
    pub fn apply(&mut self, pcm: &[f32]) -> &[f32] {
        let Self {
            gains,
            lowest,
            output,
        } = self;
        gains.clear();
        gains.extend(pcm.chunks(LEVEL_FRAME).map(|frame| {
            let peak = frame.iter().fold(0.0f32, |max, s| max.max(s.abs()));
            (LEVEL_PEAK / peak).min(LEVEL_MAX_GAIN)
        }));
        let half = LEVEL_WINDOW / 2;
        let frames = gains.len();
        let around = |i: usize| i.saturating_sub(half)..(i + half + 1).min(frames);
        // The lowest gain nearby, then a Gaussian average: a loud frame is never lifted past its peak.
        lowest.clear();
        lowest.extend((0..frames).map(|i| {
            gains[around(i)]
                .iter()
                .copied()
                .fold(LEVEL_MAX_GAIN, f32::min)
        }));
        // The weights depend only on the distance between frames. The original
        // gains are no longer needed once all the minima have been computed.
        static WEIGHTS: std::sync::LazyLock<[f32; LEVEL_WINDOW / 2 + 1]> =
            std::sync::LazyLock::new(|| {
                let sigma = (LEVEL_WINDOW as f32 / 2.0 - 1.0) / 3.0 + 1.0 / 3.0;
                std::array::from_fn(|d| {
                    let d = d as f32;
                    (-d * d / (2.0 * sigma * sigma)).exp()
                })
            });
        for (i, gain) in gains.iter_mut().enumerate() {
            let (sum, weight) = around(i).fold((0.0, 0.0), |(sum, weight), j| {
                let w = WEIGHTS[j.abs_diff(i)];
                (sum + w * lowest[j], weight + w)
            });
            *gain = sum / weight;
        }
        let smooth = gains;
        output.clear();
        output.extend(pcm.iter().enumerate().map(|(n, &sample)| {
            // Linear between frame centres, so the gain never steps.
            let x = ((n as f32 - LEVEL_FRAME as f32 / 2.0) / LEVEL_FRAME as f32).max(0.0);
            let i = (x as usize).min(smooth.len() - 1);
            let next = (i + 1).min(smooth.len() - 1);
            let t = (x - i as f32).min(1.0);
            (sample * (smooth[i] + (smooth[next] - smooth[i]) * t)).clamp(-1.0, 1.0)
        }));
        output
    }
}

pub fn params() -> WhisperVadParams {
    let mut params = WhisperVadParams::default();
    params.set_threshold(0.5);
    params.set_min_speech_duration(100);
    params.set_min_silence_duration(600);
    params.set_speech_pad(250);
    params.set_samples_overlap(0.1);
    params
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(pcm: &[f32]) -> f32 {
        pcm.iter().fold(0.0, |max, s| max.max(s.abs()))
    }

    /// `hushpen-vad.h` replaces whisper.cpp's graph. The expected values come from that graph.
    #[test]
    fn the_detector_gives_the_probabilities_of_the_original_graph() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let pcm = crate::wav::read_mono_16k(&root.join("tests/fixtures/speech-short.wav")).unwrap();
        let model = root.join("../../assets").join(MODEL);
        let mut detector = whisper_rs::WhisperVadContext::new(
            model.to_str().unwrap(),
            whisper_rs::WhisperVadContextParams::default(),
        )
        .unwrap();
        // Twice, because a new recording must not start with the state of the last one.
        for _ in 0..2 {
            detector.detect_speech(&pcm).unwrap();
            let found = detector.probabilities();
            assert_eq!(found.len(), 159);
            for (frame, expected) in [
                (0, 0.012),
                (24, 0.769),
                (40, 1.0),
                (80, 1.0),
                (90, 0.444),
                (120, 1.0),
                (153, 0.725),
            ] {
                let got = found[frame];
                assert!((got - expected).abs() < 0.01, "frame {frame}: {got}");
            }
        }
    }

    #[test]
    fn repeated_detector_windows_reuse_storage_and_forget_the_previous_level() {
        let mut leveler = Leveler::default();
        let mut pcm = vec![0.01; 37 * LEVEL_FRAME + 1];
        pcm[15 * LEVEL_FRAME] = 1.0;
        let first = leveler.apply(&pcm).to_vec();
        let buffers = |l: &Leveler| (l.gains.as_ptr(), l.lowest.as_ptr(), l.output.as_ptr());
        let before = buffers(&leveler);
        assert!(leveler.apply(&[]).is_empty());
        assert_eq!(leveler.apply(&[0.0, 0.01]), &[0.0, 0.01 * LEVEL_MAX_GAIN]);
        assert_eq!(leveler.apply(&pcm), first);
        assert_eq!(buffers(&leveler), before);
    }

    #[test]
    fn quiet_speech_is_lifted_and_silence_and_loud_audio_are_not() {
        let tone = |amplitude: f32, seconds: usize| -> Vec<f32> {
            (0..16_000 * seconds)
                .map(|n| amplitude * (n as f32 * 0.1).sin())
                .collect()
        };
        // -40 dBFS speech level comes up 20 dB, the cap.
        let quiet = even_level(&tone(0.01, 20));
        assert!((peak(&quiet) - 0.1).abs() < 0.005, "{}", peak(&quiet));
        // A loud part is never pushed past the 0.95 peak, even next to a quiet part.
        let mut mixed = tone(0.01, 10);
        mixed.extend(tone(0.9, 10));
        assert!(peak(&even_level(&mixed)) <= 0.96);
        assert!(even_level(&vec![0.0; 16_000]).iter().all(|&s| s == 0.0));
        assert!(even_level(&[]).is_empty());
        assert_eq!(even_level(&[0.5]).len(), 1);
    }

    #[test]
    fn explicit_detector_paths_never_fall_back_to_executable_resources() {
        let directory = tempfile::tempdir().unwrap();
        let supplied = directory.path().join("phone-detector.bin");
        assert!(explicit_model_path(&supplied).is_err());
        std::fs::write(&supplied, b"detector").unwrap();
        assert_eq!(
            explicit_model_path(&supplied).unwrap(),
            supplied.to_str().unwrap()
        );
    }

    #[test]
    fn every_package_layout_has_a_model_location() {
        for (binary_dir, resource_dir) in [
            ("tar", "tar"),
            (
                "Hushpen.app/Contents/MacOS",
                "Hushpen.app/Contents/Resources",
            ),
            ("usr/lib/hushpen", "usr/lib/hushpen"),
            ("usr/bin", "usr/lib/hushpen"),
        ] {
            let root = tempfile::tempdir().unwrap();
            let exe_dir = root.path().join(binary_dir);
            let resources = root.path().join(resource_dir);
            std::fs::create_dir_all(&exe_dir).unwrap();
            std::fs::create_dir_all(&resources).unwrap();
            assert!(locate(&exe_dir).is_none());
            let model = resources.join(MODEL);
            std::fs::write(&model, b"model").unwrap();
            assert_eq!(
                std::fs::canonicalize(locate(&exe_dir).unwrap()).unwrap(),
                std::fs::canonicalize(model).unwrap()
            );
        }
    }
}
