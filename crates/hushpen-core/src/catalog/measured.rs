//! What our own tests measured for the speech models of the catalog. The Models page shows these
//! numbers and orders its list by them. A new test changes only this file: put in the words right
//! for each language, and the seconds for each length that was timed.

/// The results of one speech model. A model that is not in [`MEASURED`] has no test yet.
#[derive(Debug, PartialEq)]
pub struct Measured {
    /// The id in the catalog.
    pub id: &'static str,
    /// Language code, and words right out of 100 in that language.
    right: &'static [(&'static str, f32)],
    /// Seconds of talk, and the seconds the model takes to write them on an M4 Pro Mac. The
    /// lengths rise.
    times: &'static [(u32, f32)],
}

/// The eight lengths of the speed test, with the seconds for each.
macro_rules! all_lengths {
    ($($time:expr),* $(,)?) => {{
        const TIMES: [f32; 8] = [$($time),*];
        &[
            (5, TIMES[0]),
            (15, TIMES[1]),
            (30, TIMES[2]),
            (60, TIMES[3]),
            (120, TIMES[4]),
            (300, TIMES[5]),
            (600, TIMES[6]),
            (1800, TIMES[7]),
        ]
    }};
}

pub static MEASURED: [Measured; 8] = [
    Measured {
        id: "tdt_ctc-110m-q8_0",
        right: &[("en", 93.8)],
        times: &[(60, 0.42), (1800, 11.6)],
    },
    Measured {
        id: "parakeet-v3-q4_k",
        right: &[("en", 93.6), ("de", 96.6), ("es", 97.2), ("fr", 91.1)],
        times: all_lengths![0.06, 0.14, 0.26, 0.57, 1.17, 2.89, 5.65, 16.99],
    },
    Measured {
        id: "cohere-transcribe-2-nano-q8_0",
        right: &[
            ("en", 94.2),
            ("de", 97.9),
            ("es", 97.8),
            ("fr", 92.9),
            ("ja", 93.7),
        ],
        times: all_lengths![0.1, 0.22, 0.41, 0.69, 1.35, 3.09, 6.21, 18.33],
    },
    Measured {
        id: "nemotron-labs-unified-asr-0.6b-q8_0",
        right: &[("en", 94.5)],
        times: all_lengths![0.07, 0.16, 0.33, 0.8, 1.62, 3.84, 7.8, 23.05],
    },
    Measured {
        id: "cohere-transcribe-2-q4_k",
        right: &[("en", 94.6)],
        times: &[(60, 1.14), (1800, 26.1)],
    },
    Measured {
        id: "large-v3-turbo-q5_0",
        right: &[
            ("en", 95.0),
            ("de", 91.8),
            ("es", 88.5),
            ("fr", 88.6),
            ("ja", 84.9),
        ],
        times: all_lengths![1.16, 1.35, 1.96, 2.76, 5.59, 11.09, 21.13, 64.78],
    },
    Measured {
        id: "small-q5_1",
        right: &[("en", 75.4)],
        times: &[(60, 1.51), (1800, 34.5)],
    },
    Measured {
        id: "base-q5_1",
        right: &[("en", 71.5)],
        times: &[(60, 0.66), (1800, 16.1)],
    },
];

/// The results of the model `id`.
pub fn measured(id: &str) -> Option<&'static Measured> {
    MEASURED.iter().find(|model| model.id == id)
}

/// How far `length` is from `talk`, on the scale of the time bar, where equal steps multiply.
fn apart(length: u32, talk: f32) -> f32 {
    (length as f32 / talk).ln().abs()
}

/// The timed length closest to `talk` seconds that every tested model has, so one column can show
/// a measured time in each row.
pub fn shown_length(talk: f32) -> u32 {
    let [first, rest @ ..] = &MEASURED;
    first
        .times
        .iter()
        .map(|(length, _)| *length)
        .filter(|length| rest.iter().all(|model| model.time(*length).is_some()))
        .min_by(|a, b| apart(*a, talk).total_cmp(&apart(*b, talk)))
        .unwrap_or(60)
}

impl Measured {
    /// Words right out of 100 in the language `code`.
    pub fn right(&self, code: &str) -> Option<f32> {
        self.right
            .iter()
            .find(|(known, _)| *known == code)
            .map(|(_, right)| *right)
    }

    /// The measured seconds for `length` seconds of talk.
    pub fn time(&self, length: u32) -> Option<f32> {
        self.times
            .iter()
            .find(|(known, _)| *known == length)
            .map(|(_, time)| *time)
    }

    /// About how long the model takes for `talk` seconds, from the timed lengths around it. It
    /// orders the models and is never shown.
    pub fn estimate(&self, talk: f32) -> f32 {
        let (first, time) = self.times[0];
        if talk <= first as f32 {
            return time * talk / first as f32;
        }
        let next = self
            .times
            .iter()
            .position(|(length, _)| *length as f32 >= talk)
            .unwrap_or(self.times.len() - 1);
        let ((from, slow), (to, long)) = (self.times[next - 1], self.times[next]);
        let done = (talk / from as f32).ln() / (to as f32 / from as f32).ln();
        slow * (long / slow).powf(done)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ModelKind, embedded};
    use super::*;

    #[test]
    fn every_result_belongs_to_a_speech_model_that_knows_the_language() {
        let catalog = embedded();
        for model in &MEASURED {
            let entry = catalog
                .whisper(model.id)
                .unwrap_or_else(|| panic!("{} is not in the catalog", model.id));
            assert_eq!(entry.kind, ModelKind::Speech);
            for (code, right) in model.right {
                assert!(entry.supports_language(code), "{} {code}", model.id);
                assert!((0.0..=100.0).contains(right), "{} {code}", model.id);
            }
            assert!(model.times.len() > 1, "{}", model.id);
            assert!(
                model
                    .times
                    .windows(2)
                    .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 < pair[1].1),
                "{}: longer talk takes longer",
                model.id
            );
        }
    }

    #[test]
    fn the_shown_length_is_one_that_every_model_has() {
        for (talk, length) in [(10.0, 60), (45.0, 60), (300.0, 60), (600.0, 1800)] {
            assert_eq!(shown_length(talk), length, "{talk}");
            assert!(MEASURED.iter().all(|model| model.time(length).is_some()));
        }
    }

    #[test]
    fn an_estimate_meets_the_measured_times() {
        for model in &MEASURED {
            for (length, time) in model.times {
                let near = model.estimate(*length as f32);
                assert!((near - time).abs() < 0.001, "{} {length}: {near}", model.id);
            }
        }
        let mini = measured("tdt_ctc-110m-q8_0").unwrap();
        assert!((mini.estimate(30.0) - 0.21).abs() < 0.001);
        assert!((mini.estimate(328.6) - 2.207).abs() < 0.01, "in the middle");
        assert!(measured("tinyasr-en").is_none(), "its test is not done");
    }
}
