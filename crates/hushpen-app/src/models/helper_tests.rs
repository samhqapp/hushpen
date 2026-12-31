use super::*;
use hushpen_core::catalog;

const MINI: &str = "tdt_ctc-110m-q8_0";
const PARAKEET: &str = "parakeet-v3-q4_k";
const NANO: &str = "cohere-transcribe-2-nano-q8_0";
const NEMOTRON: &str = "nemotron-labs-unified-asr-0.6b-q8_0";
const COHERE: &str = "cohere-transcribe-2-q4_k";
const TURBO: &str = "large-v3-turbo-q5_0";
const SMALL: &str = "small-q5_1";
const BASE: &str = "base-q5_1";
const TINY: &str = "tinyasr-en";

const MODELS: [&str; 9] = [
    TINY, NEMOTRON, PARAKEET, NANO, COHERE, MINI, TURBO, SMALL, BASE,
];

/// The order for a language, and whether its first model is the best one.
fn order(code: &str, goal: Goal, save_ram: bool, talk: f32) -> (Vec<&'static str>, bool) {
    let contenders = MODELS.map(|id| {
        let entry = catalog::embedded().whisper(id).unwrap();
        Contender {
            tested: measured::measured(id).and_then(|model| Some((model, model.right(code)?))),
            ram: entry.info.as_ref().unwrap().ram_peak_bytes,
            knows_language: entry.supports_language(code),
        }
    });
    let answers = Answers {
        goal,
        save_ram,
        talk,
    };
    let (order, best) = rank(&contenders, answers);
    assert_eq!(order.len(), MODELS.len(), "every model keeps a row");
    assert!(best.is_none() || best == order.first().copied());
    (
        order.into_iter().map(|index| MODELS[index]).collect(),
        best.is_some(),
    )
}

/// The first models for each answer, as the website orders them.
#[test]
fn the_order_is_the_one_of_the_website() {
    use Goal::{Accuracy, Balanced, Speed};
    for (code, goal, talk, expected) in [
        (
            "en",
            Speed,
            0.0,
            [MINI, NEMOTRON, PARAKEET, COHERE, NANO, TURBO].as_slice(),
        ),
        (
            "en",
            Speed,
            0.28,
            &[MINI, PARAKEET, NEMOTRON, NANO, COHERE, TURBO],
        ),
        (
            "en",
            Speed,
            1.0,
            &[MINI, PARAKEET, NANO, NEMOTRON, COHERE, TURBO],
        ),
        (
            "en",
            Balanced,
            0.0,
            &[NEMOTRON, COHERE, NANO, TURBO, MINI, PARAKEET],
        ),
        (
            "en",
            Balanced,
            0.28,
            &[NEMOTRON, COHERE, MINI, NANO, TURBO, PARAKEET],
        ),
        (
            "en",
            Balanced,
            0.5,
            &[NEMOTRON, MINI, NANO, COHERE, PARAKEET, TURBO],
        ),
        (
            "en",
            Balanced,
            1.0,
            &[MINI, NANO, NEMOTRON, COHERE, PARAKEET, TURBO],
        ),
        (
            "en",
            Accuracy,
            0.28,
            &[TURBO, COHERE, NEMOTRON, NANO, MINI, PARAKEET],
        ),
        ("de", Speed, 0.28, &[PARAKEET, NANO, TURBO]),
        ("de", Balanced, 0.28, &[NANO, PARAKEET, TURBO]),
        ("de", Accuracy, 1.0, &[NANO, PARAKEET, TURBO]),
        ("ja", Balanced, 0.28, &[NANO]),
    ] {
        let (order, best) = order(code, goal, false, talk);
        assert_eq!(&order[..expected.len()], expected, "{code} {goal:?} {talk}");
        assert!(best);
    }
}

#[test]
fn large_models_go_down_when_ram_matters() {
    for (goal, talk) in [
        (Goal::Speed, 0.0),
        (Goal::Balanced, 0.28),
        (Goal::Accuracy, 1.0),
    ] {
        let (order, _) = order("en", goal, true, talk);
        assert_eq!(order[..4], [MINI, PARAKEET, SMALL, BASE], "{goal:?}");
        assert_eq!(order[8], TINY, "its test is not done");
    }
    // Both tested models for Japanese are large, so the smaller one is the best.
    let (order, best) = order("ja", Goal::Balanced, true, 0.28);
    assert_eq!(order[..2], [TURBO, NANO]);
    assert!(best);
}

#[test]
fn models_without_a_test_or_the_language_stay_below_the_rest() {
    let (english, _) = order("en", Goal::Balanced, false, 0.28);
    assert_eq!(english[6..], [SMALL, BASE, TINY], "far below, then no test");

    let (german, _) = order("de", Goal::Balanced, false, 0.28);
    assert_eq!(german[3..7], [NEMOTRON, COHERE, SMALL, BASE], "no test");
    assert_eq!(german[7..], [TINY, MINI], "no German");

    let (hindi, best) = order("hi", Goal::Balanced, false, 0.28);
    assert!(!best, "no model has a test in Hindi, so none is the best");
    assert_eq!(hindi[..3], [TURBO, SMALL, BASE], "the ones that know it");
}

#[test]
fn the_bar_reads_in_round_times() {
    assert_eq!(STEPS.map(talk_place_and_back), STEPS);
    for (place, shown, said) in [
        (0.0, "~10s", "about 10 seconds"),
        (0.28, "~45s", "about 45 seconds"),
        (0.35, "~1m", "about 1 minute"),
        (0.5, "~2m", "about 2 minutes"),
        (0.95, "~20m", "about 20 minutes"),
        (1.0, "30m+", "30 minutes or more"),
    ] {
        let talk = talk_at(place);
        assert_eq!(
            (reading(talk).as_str(), aloud(talk).as_str()),
            (shown, said)
        );
    }
}

fn talk_place_and_back(seconds: u32) -> u32 {
    talk_at(place_of(seconds))
}

#[test]
fn an_arrow_key_moves_the_bar_to_the_next_round_time() {
    let mut place = 0.0;
    let mut seen = vec![talk_at(place)];
    for _ in 1..STEPS.len() {
        place = stepped(place, true);
        seen.push(talk_at(place));
    }
    assert_eq!(seen, STEPS);
    assert_eq!(stepped(place, true), 1.0, "it stops at the end");
    assert_eq!(talk_at(stepped(place, false)), 1200);
    assert_eq!(stepped(0.0, false), 0.0);
}
