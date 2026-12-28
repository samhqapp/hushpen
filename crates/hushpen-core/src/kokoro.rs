//! The Kokoro voice model: the files of its catalog entry and the voices it speaks.
//!
//! sherpa-onnx 2.0 has no espeak-ng, so the worker turns text into phonemes itself with misaki's
//! US and British lexicons, which it bundles (D-69), and only the English voices are offered.
//!
//! The weights are Kokoro v1.0 from onnx-community. sherpa-onnx's own all-int8 export lost 6 dB
//! at 1-3 kHz and added low rumble and DC against the original model (D-28).
//!
//! Apple gets `model_q8f16`: int8 matrix weights with float16 everywhere else, within 2-4 dB
//! flat. `model_uint8` makes speech 4.2 times as fast on an M4 Pro Mac with 8 threads, but it is
//! 91 MB larger, and the owner chose the smaller file (#190).
//!
//! Android and ARM Linux get `model_uint8`: int8 matrix weights with float32 everywhere else,
//! within 0.7 dB of the full precision file. ONNX Runtime calculates float16 as such there, and
//! `model_q8f16` holds integers above 65504, the largest float16, so its sound was not a number:
//! silence. Apple's build has no float16 code and turns it into float32.
//!
//! x86-64 gets `model_fp16`, float16 throughout. ONNX Runtime runs int8 convolutions slowly
//! there: a four-core Ryzen 3 2200G took 1.8 s for each second of speech, and takes 0.7 s now.

pub mod search;

/// The catalog id of the model, also its folder in `models/tts/`.
pub const MODEL_ID: &str = "kokoro-82m-int8";
/// The pinned weights, which carry no sherpa-onnx metadata. The name is the same for every
/// processor and every earlier pin, so an update replaces the file in place.
pub const MODEL_FILE: &str = "model.int8.onnx";
/// The copy of [`MODEL_FILE`] with sherpa-onnx's metadata added, which the worker writes next
/// to it and loads.
pub const RUN_MODEL_FILE: &str = "model.sherpa.onnx";
pub const VOICES_FILE: &str = "voices.bin";
pub const TOKENS_FILE: &str = "tokens.txt";
/// Every file the worker opens, in the order the catalog lists them.
pub const FILES: [&str; 3] = [MODEL_FILE, VOICES_FILE, TOKENS_FILE];
/// Files earlier versions downloaded into the model folder and nothing reads now: sherpa-onnx's
/// US lexicon (6 MB), unused since the worker bundles misaki's (D-69).
pub const RETIRED_FILES: [&str; 1] = ["lexicon-us-en.txt"];
/// The rate Kokoro speaks at.
pub const SAMPLE_RATE: u32 = 24_000;
pub const DEFAULT_VOICE: &str = "af_heart";

/// The speakers in `voices.bin`, as the model's `n_speakers` says. The library refuses a voices
/// file of any other size.
pub const SPEAKERS: usize = 54;
/// The style vectors of one speaker: one row for each phoneme count up to 510, each of 256
/// floats (the model's `style_dim` is `510,1,256`). A file holds the speakers one after the
/// other, in little-endian `f32`.
pub const STYLE_ROWS: usize = 510;
pub const STYLE_WIDTH: usize = 256;
/// The bytes of one speaker in `voices.bin`.
pub const SPEAKER_BYTES: usize = STYLE_ROWS * STYLE_WIDTH * 4;
/// The bytes of `voices.bin`.
pub const VOICES_BYTES: usize = SPEAKERS * SPEAKER_BYTES;
/// The speaker a mix file holds the blend in: `em_santa`, a Spanish voice the English phonemes
/// do not suit, so every offered voice stays in the file as it is.
pub const MIX_SPEAKER: i32 = 53;
/// The folder in `models/tts/` that keeps the voices files of mixes.
pub const MIX_DIR: &str = "mixes";
/// The most voices one blend takes.
pub const MIX_MAX_VOICES: usize = 4;
/// The weights a voice of a blend takes, as the Blend sliders set them. Shares are each
/// weight over the sum of all weights.
pub const MIX_WEIGHTS: std::ops::RangeInclusive<u8> = 5..=100;
pub const DEFAULT_MIX_WEIGHT: u8 = 50;

/// One voice: its id in the model's speaker table, its speaker number there, and the grades of
/// Kokoro's VOICES.md (hexgrad/Kokoro-82M, v1.0 voices). An empty grade is one VOICES.md leaves
/// blank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KokoroVoice {
    /// `af_heart`: `a` is US and `b` British English, `f` or `m` the voice, then its name.
    pub id: &'static str,
    pub speaker: i32,
    /// The Overall Grade, `A` to `F+`.
    pub grade: &'static str,
    /// The Target Quality: how clean the reference audio is and how well its text matches it.
    pub quality: &'static str,
    /// How much of its audio the model trained on.
    pub training: &'static str,
    /// The trait symbols of VOICES.md, such as `🚺❤️`.
    pub traits: &'static str,
}

impl KokoroVoice {
    /// `af_heart` is `Heart`.
    pub fn name(&self) -> String {
        let base = self.id.get(3..).unwrap_or(self.id);
        let mut chars = base.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(chars).collect()
        })
    }

    pub fn language(&self) -> &'static str {
        if self.id.starts_with('b') {
            "en-GB"
        } else {
            "en-US"
        }
    }

    /// The accent and the voice, for a menu that groups the voices: `American, female`.
    pub fn group(&self) -> &'static str {
        match self.id.get(..2) {
            Some("af") => "American, female",
            Some("am") => "American, male",
            Some("bf") => "British, female",
            _ => "British, male",
        }
    }
}

const HH: &str = "10 to 100 hours";
const H: &str = "1 to 10 hours";
const MM: &str = "10 to 100 minutes";
const M: &str = "1 to 10 minutes";

const fn voice(
    id: &'static str,
    speaker: i32,
    traits: &'static str,
    quality: &'static str,
    training: &'static str,
    grade: &'static str,
) -> KokoroVoice {
    KokoroVoice {
        id,
        speaker,
        grade,
        quality,
        training,
        traits,
    }
}

/// The English voices of `kokoro-int8-multi-lang-v1_0`, numbered as in its speaker table
/// (speakers 28 to 53 speak languages the English phonemes do not cover). The traits, Target
/// Quality, Training Duration, and Overall Grade columns copy VOICES.md.
pub const VOICES: [KokoroVoice; 28] = [
    voice("af_alloy", 0, "🚺", "B", MM, "C"),
    voice("af_aoede", 1, "🚺", "B", H, "C+"),
    voice("af_bella", 2, "🚺🔥", "A", HH, "A-"),
    voice("af_heart", 3, "🚺❤️", "", "", "A"),
    voice("af_jessica", 4, "🚺", "C", MM, "D"),
    voice("af_kore", 5, "🚺", "B", H, "C+"),
    voice("af_nicole", 6, "🚺🎧", "B", HH, "B-"),
    voice("af_nova", 7, "🚺", "B", MM, "C"),
    voice("af_river", 8, "🚺", "C", MM, "D"),
    voice("af_sarah", 9, "🚺", "B", H, "C+"),
    voice("af_sky", 10, "🚺", "B", M, "C-"),
    voice("am_adam", 11, "🚹", "D", H, "F+"),
    voice("am_echo", 12, "🚹", "C", MM, "D"),
    voice("am_eric", 13, "🚹", "C", MM, "D"),
    voice("am_fenrir", 14, "🚹", "B", H, "C+"),
    voice("am_liam", 15, "🚹", "C", MM, "D"),
    voice("am_michael", 16, "🚹", "B", H, "C+"),
    voice("am_onyx", 17, "🚹", "C", MM, "D"),
    voice("am_puck", 18, "🚹", "B", H, "C+"),
    voice("am_santa", 19, "🚹", "C", M, "D-"),
    voice("bf_alice", 20, "🚺", "C", MM, "D"),
    voice("bf_emma", 21, "🚺", "B", HH, "B-"),
    voice("bf_isabella", 22, "🚺", "B", MM, "C"),
    voice("bf_lily", 23, "🚺", "C", MM, "D"),
    voice("bm_daniel", 24, "🚹", "C", MM, "D"),
    voice("bm_fable", 25, "🚹", "B", MM, "C"),
    voice("bm_george", 26, "🚹", "B", MM, "C"),
    voice("bm_lewis", 27, "🚹", "C", H, "D+"),
];

pub fn find_voice(id: &str) -> Option<&'static KokoroVoice> {
    VOICES.iter().find(|voice| voice.id == id)
}

/// Two to [`MIX_MAX_VOICES`] voices blended into one: their style vectors, weighted by their
/// shares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceMix {
    /// Each voice and its share in percent. The shares are 1 or more and add up to 100.
    pub parts: Vec<(&'static KokoroVoice, u8)>,
}

impl VoiceMix {
    /// The blend of voices with weights in any unit, such as the [`MIX_WEIGHTS`] of the Blend
    /// sliders. The shares are rounded to whole percents that add up to 100. `None` for fewer
    /// than two voices or more than [`MIX_MAX_VOICES`], an unknown voice, a voice twice, or a
    /// weight of 0.
    pub fn new(weighted: &[(&str, u32)]) -> Option<Self> {
        if !(2..=MIX_MAX_VOICES).contains(&weighted.len())
            || weighted.iter().any(|(_, weight)| *weight == 0)
        {
            return None;
        }
        let voices = weighted
            .iter()
            .map(|(id, _)| find_voice(id))
            .collect::<Option<Vec<_>>>()?;
        if voices
            .iter()
            .enumerate()
            .any(|(i, voice)| voices[..i].contains(voice))
        {
            return None;
        }
        // Four u32 weights can overflow u32, but their sum is exact in f64.
        let total: f64 = weighted.iter().map(|(_, weight)| f64::from(*weight)).sum();
        let shares = percents(
            &weighted
                .iter()
                .map(|(_, weight)| f64::from(*weight) * 100.0 / total)
                .collect::<Vec<_>>(),
        );
        Some(Self {
            parts: voices.into_iter().zip(shares).collect(),
        })
    }

    /// Reads the voice id of a mix, such as `af_heart:70+am_adam:30`. The shares add up to 100.
    pub fn parse(id: &str) -> Option<Self> {
        let mut weighted = Vec::new();
        for part in id.split('+') {
            if weighted.len() == MIX_MAX_VOICES {
                return None;
            }
            let (voice, percent) = part.split_once(':')?;
            weighted.push((voice, u32::from(percent.parse::<u8>().ok()?)));
        }
        if weighted.iter().map(|(_, share)| share).sum::<u32>() != 100 {
            return None;
        }
        // Shares that add up to 100 round to themselves.
        Self::new(&weighted)
    }

    /// The voice id that `Speak` takes for this mix.
    pub fn id(&self) -> String {
        self.joined(':', "+")
    }

    /// The weight of each voice, in the order of [`Self::parts`]. They add up to 1.
    pub fn weights(&self) -> Vec<f32> {
        self.parts
            .iter()
            .map(|(_, share)| f32::from(*share) / 100.0)
            .collect()
    }

    /// The name of the voices file in [`MIX_DIR`]: one file for each blend.
    pub fn file_name(&self) -> String {
        format!("{}.bin", self.joined('-', "+"))
    }

    fn joined(&self, inner: char, outer: &str) -> String {
        self.parts
            .iter()
            .map(|(voice, share)| format!("{}{inner}{share}", voice.id))
            .collect::<Vec<_>>()
            .join(outer)
    }
}

/// Whole percents that add up to 100 from exact ones that do (largest remainder first), each
/// at least 1.
fn percents(exact: &[f64]) -> Vec<u8> {
    let mut shares: Vec<u32> = exact.iter().map(|share| share.floor() as u32).collect();
    let mut order: Vec<usize> = (0..exact.len()).collect();
    order.sort_by(|a, b| {
        (exact[*b] - exact[*b].floor()).total_cmp(&(exact[*a] - exact[*a].floor()))
    });
    let missing = 100u32.saturating_sub(shares.iter().sum());
    for index in order.iter().cycle().take(missing as usize) {
        shares[*index] += 1;
    }
    // A share under 1% takes a point from the largest.
    while let Some(zero) = shares.iter().position(|share| *share == 0) {
        let largest = (0..shares.len()).max_by_key(|i| shares[*i]).unwrap_or(0);
        shares[largest] -= 1;
        shares[zero] = 1;
    }
    shares.into_iter().map(|share| share as u8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speaker_numbers_follow_the_table_order() {
        for (index, voice) in VOICES.iter().enumerate() {
            assert_eq!(
                usize::try_from(voice.speaker).ok(),
                Some(index),
                "{}",
                voice.id
            );
        }
    }

    #[test]
    fn names_and_languages_come_from_the_id() {
        let heart = find_voice(DEFAULT_VOICE).unwrap();
        assert_eq!(
            (heart.name(), heart.language()),
            ("Heart".to_owned(), "en-US")
        );
        let george = find_voice("bm_george").unwrap();
        assert_eq!(
            (george.name(), george.language()),
            ("George".to_owned(), "en-GB")
        );
        assert!(find_voice("zf_xiaobei").is_none());
    }

    #[test]
    fn the_voices_file_layout_matches_the_shipped_file() {
        // voices.bin of kokoro-int8-multi-lang-v1_0, as the catalog pins it.
        assert_eq!(VOICES_BYTES, 28_200_960);
        assert!(usize::try_from(MIX_SPEAKER).unwrap() < SPEAKERS);
        assert!(VOICES.iter().all(|voice| voice.speaker != MIX_SPEAKER));
    }

    fn pair(percent: u32) -> VoiceMix {
        VoiceMix::new(&[("af_heart", 100 - percent), ("am_adam", percent)]).unwrap()
    }

    #[test]
    fn a_mix_id_round_trips_and_its_weights_add_up_to_one() {
        let mix = pair(30);
        assert_eq!(mix.id(), "af_heart:70+am_adam:30");
        assert_eq!(VoiceMix::parse(&mix.id()), Some(mix.clone()));
        assert_eq!(mix.weights(), [0.7, 0.3]);
        let three = VoiceMix::parse("af_heart:50+am_adam:30+bf_emma:20").unwrap();
        assert_eq!(three.id(), "af_heart:50+am_adam:30+bf_emma:20");
        assert_eq!(three.weights(), [0.5, 0.3, 0.2]);
    }

    #[test]
    fn slider_weights_become_whole_shares_that_add_up_to_100() {
        let shares = |weighted: &[(&str, u32)]| -> Vec<u8> {
            let mix = VoiceMix::new(weighted).unwrap();
            assert_eq!(
                mix.parts.iter().map(|(_, s)| u32::from(*s)).sum::<u32>(),
                100
            );
            mix.parts.iter().map(|(_, share)| *share).collect()
        };
        assert_eq!(shares(&[("af_heart", 50), ("am_adam", 50)]), [50, 50]);
        assert_eq!(
            shares(&[("af_heart", 50), ("am_adam", 50), ("bf_emma", 50)]),
            [34, 33, 33]
        );
        assert_eq!(
            shares(&[
                ("af_heart", 100),
                ("am_adam", 25),
                ("bf_emma", 25),
                ("bm_george", 50)
            ]),
            [50, 13, 12, 25]
        );
        // The smallest weight beside three of the largest still gets a share.
        let tiny = shares(&[
            ("af_heart", 100),
            ("am_adam", 100),
            ("bf_emma", 100),
            ("bm_lewis", 5),
        ]);
        assert!(tiny.iter().all(|share| *share >= 1), "{tiny:?}");
        for weight in MIX_WEIGHTS {
            let all = shares(&[("af_bella", u32::from(weight)), ("bf_emma", 100)]);
            assert!(all.iter().all(|share| *share >= 1), "{weight}");
        }
    }

    #[test]
    fn large_weights_keep_their_relative_shares() {
        let equal = VoiceMix::new(&[("af_heart", u32::MAX), ("am_adam", u32::MAX)]);
        assert_eq!(equal, Some(pair(50)));
        let tiny = VoiceMix::new(&[("af_heart", u32::MAX), ("am_adam", 1)]);
        assert_eq!(tiny, Some(pair(1)));
    }

    #[test]
    fn a_malformed_mix_is_refused() {
        for id in [
            "af_heart",
            "af_heart:50+af_heart:50",
            "af_heart:60+am_adam:50",
            "af_heart:100+am_adam:0",
            "af_heart:0+am_adam:100",
            "af_heart:50+zf_xiaobei:50",
            "af_heart:50+am_adam",
            "af_heart:-5+am_adam:105",
            "af_heart:50+am_adam:50+bf_emma:0",
            "af_heart:20+am_adam:20+bf_emma:20+bm_george:20+bm_lewis:20",
        ] {
            assert_eq!(VoiceMix::parse(id), None, "{id}");
        }
        assert_eq!(VoiceMix::new(&[("af_heart", 50)]), None);
        assert_eq!(VoiceMix::new(&[("af_heart", 50), ("am_adam", 0)]), None);
    }

    #[test]
    fn each_blend_has_its_own_cache_file() {
        assert_eq!(pair(50).file_name(), "af_heart-50+am_adam-50.bin");
        assert_eq!(pair(50).file_name(), pair(50).file_name());
        assert_ne!(pair(50).file_name(), pair(60).file_name());
        let swapped = VoiceMix::new(&[("am_adam", 50), ("af_heart", 50)]).unwrap();
        assert_ne!(pair(50).file_name(), swapped.file_name());
    }
}
