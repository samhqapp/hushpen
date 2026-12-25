use super::voice_print::VoicePrint;
use super::*;

/// A made voice: pulses at the pitch, through the resonances of a throat and mouth.
struct Voice {
    pitch: f32,
    /// A longer throat has lower resonances.
    size: f32,
}

const LOW: Voice = Voice {
    pitch: 105.0,
    size: 1.0,
};
const HIGH: Voice = Voice {
    pitch: 210.0,
    size: 1.18,
};
const MIDDLE: Voice = Voice {
    pitch: 150.0,
    size: 1.08,
};

/// The first three resonances of a, e, i, o, and u, in Hz.
const VOWELS: [[f32; 3]; 5] = [
    [730.0, 1090.0, 2440.0],
    [530.0, 1840.0, 2480.0],
    [270.0, 2290.0, 3010.0],
    [570.0, 840.0, 2410.0],
    [300.0, 870.0, 2240.0],
];

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 as f32 / u32::MAX as f32 - 0.5
    }
}

impl Voice {
    fn say(&self, ms: u64, noise: &mut Noise) -> Vec<f32> {
        let rate = RATE as f32;
        let mut memory = [[0.0f32; 2]; 3];
        let mut phase = 0.0;
        let count = (ms * u64::from(RATE) / 1000) as usize;
        let mut sound: Vec<f32> = (0..count)
            .map(|n| {
                let time = n as f32 / rate;
                // A new vowel five times a second, and a pitch that moves as in a sentence.
                let vowel = VOWELS[(time * 5.0) as usize * 3 % VOWELS.len()];
                phase += self.pitch * (1.0 + 0.06 * (time * 4.0).sin()) / rate;
                let mut sample = noise.next() * 0.02;
                if phase >= 1.0 {
                    phase -= 1.0;
                    sample += 1.0;
                }
                for (hz, y) in vowel.iter().zip(&mut memory) {
                    let r = (-std::f32::consts::PI * 90.0 / rate).exp();
                    let turn = 2.0 * std::f32::consts::PI * hz * self.size / rate;
                    let out = sample * (1.0 - r) + 2.0 * r * turn.cos() * y[0] - r * r * y[1];
                    *y = [out, y[0]];
                    sample = out;
                }
                sample
            })
            .collect();
        let peak = sound.iter().fold(1e-9f32, |peak, s| peak.max(s.abs()));
        sound.iter_mut().for_each(|s| *s *= 0.4 / peak);
        sound
    }
}

/// A conversation in a room with a little noise, and who said each line.
fn talk(lines: &[(&Voice, u64)]) -> (Vec<f32>, Vec<Span>) {
    let mut noise = Noise(1);
    let mut sound = Vec::new();
    let mut spans = Vec::new();
    let now = |sound: &Vec<f32>| sound.len() as u64 * 1000 / u64::from(RATE);
    for (voice, ms) in lines {
        sound.extend((0..RATE / 2).map(|_| noise.next() * 0.002));
        let start = now(&sound);
        sound.extend(voice.say(*ms, &mut noise));
        spans.push(Span::new(start, now(&sound)));
    }
    sound.extend((0..RATE / 2).map(|_| noise.next() * 0.002));
    (sound, spans)
}

fn speech_in(sound: &[f32]) -> Vec<Span> {
    let mut finder = SpeechFinder::default();
    // Blocks that do not fit the frames, as a sound card gives them.
    sound.chunks(441).for_each(|block| finder.push(block));
    finder.finish()
}

fn who(lines: &[(&Voice, u64)]) -> Vec<usize> {
    let (sound, spans) = talk(lines);
    let at = |ms: u64| ((ms * u64::from(RATE) / 1000) as usize).min(sound.len());
    let turns = diarize(
        &speech_in(&sound),
        |span| sound[at(span.start_ms)..at(span.end_ms)].to_vec(),
        &mut VoicePrint::default(),
    );
    label(&spans, &turns).into_iter().flatten().collect()
}

#[test]
fn speech_is_found_where_somebody_talks() {
    let (sound, spans) = talk(&[(&LOW, 2_000), (&HIGH, 1_500), (&LOW, 900)]);
    let found = speech_in(&sound);
    assert_eq!(found.len(), spans.len(), "{found:?}");
    for (found, real) in found.iter().zip(&spans) {
        assert!(
            found.start_ms.abs_diff(real.start_ms) <= 60,
            "{found:?} {real:?}"
        );
        assert!(
            found.end_ms.abs_diff(real.end_ms) <= 60,
            "{found:?} {real:?}"
        );
    }
}

#[test]
fn silence_noise_and_broken_samples_hold_no_speech() {
    let mut noise = Noise(3);
    let hiss: Vec<f32> = (0..RATE * 5).map(|_| noise.next() * 0.01).collect();
    assert_eq!(speech_in(&hiss), []);
    assert_eq!(speech_in(&vec![0.0; RATE as usize * 5]), []);
    assert_eq!(speech_in(&vec![f32::NAN; RATE as usize]), []);
    assert_eq!(speech_in(&[]), []);
}

#[test]
fn one_voice_is_one_speaker() {
    for voice in [&LOW, &MIDDLE, &HIGH] {
        let lines = [
            (voice, 2_500),
            (voice, 1_800),
            (voice, 4_000),
            (voice, 7_000),
        ];
        assert_eq!(who(&lines), [0, 0, 0, 0]);
    }
}

#[test]
fn two_voices_that_take_turns_are_told_apart() {
    let lines = [
        (&HIGH, 2_500),
        (&LOW, 2_000),
        (&HIGH, 3_500),
        (&HIGH, 1_500),
        (&LOW, 6_500),
        (&HIGH, 2_000),
    ];
    // The one who talks first is Speaker 1, whatever the voice.
    assert_eq!(who(&lines), [0, 1, 0, 0, 1, 0]);
}

#[test]
fn three_voices_are_told_apart() {
    let lines = [
        (&LOW, 2_500),
        (&HIGH, 2_500),
        (&MIDDLE, 2_500),
        (&LOW, 2_000),
        (&MIDDLE, 3_000),
        (&HIGH, 2_000),
    ];
    assert_eq!(who(&lines), [0, 1, 2, 0, 2, 1]);
}

#[test]
fn a_very_short_answer_takes_a_known_speaker() {
    let found = who(&[(&LOW, 3_000), (&HIGH, 3_000), (&HIGH, 400)]);
    assert_eq!(found, [0, 1, 1]);
}

#[test]
fn the_voice_print_needs_a_voice() {
    let mut print = VoicePrint::default();
    let mut noise = Noise(9);
    let hiss: Vec<f32> = (0..RATE * 2).map(|_| noise.next()).collect();
    assert_eq!(print.embed(&hiss), None);
    assert_eq!(print.embed(&vec![0.0; RATE as usize]), None);
    assert_eq!(print.embed(&[]), None);
    assert_eq!(print.embed(&[0.1; 100]), None);
}

#[test]
fn loudness_does_not_change_the_voice() {
    let mut print = VoicePrint::default();
    let sound = LOW.say(3_000, &mut Noise(1));
    let quiet: Vec<f32> = sound.iter().map(|s| s * 0.05).collect();
    let (a, b) = (print.embed(&sound).unwrap(), print.embed(&quiet).unwrap());
    let apart: f32 = a.iter().zip(&b).map(|(a, b)| (a - b) * (a - b)).sum();
    assert!(apart < 0.1 * print.same_voice(), "{apart}");
}

#[test]
fn long_speech_is_cut_into_even_pieces() {
    let speech = [
        Span::new(0, 400),
        Span::new(1_000, 4_000),
        Span::new(5_000, 15_000),
    ];
    let pieces = chunks(&speech);
    assert_eq!(pieces[..2], speech[..2]);
    assert_eq!(pieces.last().unwrap().end_ms, 15_000);
    let long = &pieces[2..];
    assert!(long.windows(2).all(|two| two[0].end_ms == two[1].start_ms));
    assert!(
        long.iter()
            .all(|p| (2_000..=CHUNK_MS).contains(&p.len_ms())),
        "{long:?}"
    );
    assert_eq!(chunks(&[Span::new(5, 5)]), []);
}

fn seconds(count: u64) -> Vec<Span> {
    (0..count)
        .map(|n| Span::new(n * 5_000, n * 5_000 + 3_000))
        .collect()
}

fn point(at: f32) -> Option<Vec<f32>> {
    Some(vec![at, 0.0])
}

#[test]
fn pieces_without_a_voice_take_the_nearest_piece_in_time() {
    let voices = [
        None,
        point(0.0),
        None,
        point(9.0),
        None,
        Some(vec![f32::NAN, 0.0]),
    ];
    let turns = group(&seconds(6), &voices, Grouping::new(1.0));
    let speakers: Vec<usize> = turns.iter().map(|turn| turn.speaker).collect();
    assert_eq!(speakers, [0, 0, 0, 1, 1, 1]);
}

#[test]
fn speech_with_no_voice_at_all_is_one_speaker() {
    let turns = group(&seconds(3), &[None, None, None], Grouping::new(1.0));
    assert!(turns.iter().all(|turn| turn.speaker == 0) && turns.len() == 3);
    assert_eq!(group(&[], &[], Grouping::new(1.0)), []);
}

#[test]
fn a_cough_is_no_speaker_and_the_limit_on_speakers_holds() {
    let mut spans = seconds(4);
    spans[2].end_ms = spans[2].start_ms + 800;
    let voices = [point(0.0), point(9.0), point(4.0), point(9.0)];
    let turns = group(&spans, &voices, Grouping::new(1.0));
    assert_eq!(turns.iter().map(|t| t.speaker).max(), Some(1));

    let many: Vec<_> = (0..30).map(|n| point(n as f32 * 10.0)).collect();
    let limits = Grouping {
        same_voice: 1.0,
        max_speakers: 4,
    };
    let turns = group(&seconds(30), &many, limits);
    assert_eq!(turns.iter().map(|t| t.speaker).max(), Some(3));
}

#[test]
fn a_long_meeting_groups_a_part_and_places_the_rest() {
    let count = 2_000;
    let voices: Vec<_> = (0..count)
        .map(|n| point((n / 7 % 2) as f32 * 9.0 + (n % 5) as f32 * 0.05))
        .collect();
    let spans = seconds(count);
    let labels = label(&spans, &group(&spans, &voices, Grouping::new(1.0)));
    for (n, speaker) in labels.iter().enumerate() {
        assert_eq!(*speaker, Some(n / 7 % 2), "piece {n}");
    }
}

#[test]
fn a_line_takes_the_speaker_who_talks_most_in_it() {
    let turn = |start, end, speaker| Turn {
        span: Span::new(start, end),
        speaker,
    };
    let turns = [
        turn(0, 1_000, 0),
        turn(1_000, 4_000, 1),
        turn(6_000, 7_000, 0),
    ];
    let lines = [
        Span::new(0, 900),
        Span::new(500, 2_500),
        Span::new(4_100, 4_300),
        Span::new(5_800, 5_900),
        Span::new(9_000, 9_500),
    ];
    let found: Vec<usize> = label(&lines, &turns).into_iter().flatten().collect();
    assert_eq!(found, [0, 1, 1, 0, 0]);
    assert_eq!(label(&lines[..1], &[]), [None]);
}

#[test]
fn a_turn_crosses_the_pipe_and_nothing_else_reads_as_one() {
    let turn = Turn {
        span: Span::new(80, 4_160),
        speaker: 2,
    };
    assert_eq!(Turn::from_line(&turn.to_line()), Some(turn));
    for line in ["turn 1 2", "turn 1 2 3 4", "turn a 2 3", "step 0.5", "done"] {
        assert_eq!(Turn::from_line(line), None, "{line}");
    }
}

#[test]
fn names_are_one_line_and_an_empty_one_goes_back() {
    assert_eq!(default_name(0), "Speaker 1");
    assert_eq!(clean_name("  Ana\n Ruiz ").as_deref(), Some("Ana Ruiz"));
    assert_eq!(clean_name(" \t"), None);
    assert_eq!(
        clean_name(&"é".repeat(99)).unwrap().chars().count(),
        NAME_CHARS
    );
}
