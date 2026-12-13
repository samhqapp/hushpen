use super::*;
use std::collections::HashMap;

fn tags(text: &str) -> Vec<Tag> {
    let tokens: Vec<&str> = text.split(' ').collect();
    Perceptron::default()
        .tag(&tokens)
        .into_iter()
        .map(Option::unwrap)
        .collect()
}

/// The tag of `word` in `text`, whose tokens are split by spaces.
fn tag_of(text: &str, word: &str) -> Tag {
    let at = text.split(' ').position(|t| t == word).unwrap();
    tags(text)[at]
}

#[test]
fn model_loads_fast() {
    let started = std::time::Instant::now();
    let tagger = Perceptron::default();
    assert!(tagger.features() > 10_000);
    // Loading reads the bytes in place; a debug build is slower, so this only catches a copy.
    assert!(
        started.elapsed().as_millis() < 50,
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn every_token_gets_a_tag() {
    assert_eq!(tags("Hi . How are you ? Fine").len(), 7);
    assert!(Perceptron::default().tag(&[]).is_empty());
}

#[test]
fn read_past_and_present() {
    assert_eq!(tag_of("I read it yesterday .", "read"), "VBD");
    assert_eq!(tag_of("She read the letter twice .", "read"), "VBD");
    assert_eq!(tag_of("I will read it tomorrow .", "read"), "VB");
    assert_eq!(tag_of("They read every night .", "read"), "VB");
    assert_eq!(tag_of("She has read the book .", "read"), "VBN");
}

#[test]
fn verbs_and_nouns_with_stress_shift() {
    assert!(tag_of("Please record the call .", "record").starts_with("VB"));
    assert!(tag_of("She broke the world record .", "record").starts_with("NN"));
    assert!(tag_of("I object to this plan .", "object").starts_with("VB"));
    assert!(tag_of("A strange object fell .", "object").starts_with("NN"));
    assert!(tag_of("We need to increase the budget .", "increase").starts_with("VB"));
    assert!(tag_of("The increase was small .", "increase").starts_with("NN"));
}

#[test]
fn verbs_and_adjectives() {
    assert!(tag_of("We live near the coast .", "live").starts_with("VB"));
    assert!(!tag_of("We watched a live show .", "live").starts_with("VB"));
    assert!(tag_of("Please close the door .", "close").starts_with("VB"));
    assert_eq!(tag_of("She is a close friend .", "close"), "JJ");
}

#[test]
fn used_to() {
    assert_eq!(tag_of("I used to live there .", "used"), "VBD");
    assert_eq!(tag_of("He is used to working late .", "used"), "JJ");
    assert_eq!(tag_of("The money was used to buy food .", "used"), "VBN");
}

#[test]
fn senses_the_tag_cannot_tell() {
    assert_eq!(tag_of("He plays bass in a band .", "bass"), "JJ");
    assert_eq!(tag_of("We caught a bass in the lake .", "bass"), "NN");
    assert_eq!(tag_of("There is a tear in my jacket .", "tear"), "VB");
    assert!(tag_of("A tear rolled down her cheek .", "tear").starts_with("NN"));
    assert_eq!(tag_of("The actors took a bow .", "bow"), "VB");
    assert!(tag_of("She tied a red bow .", "bow").starts_with("NN"));
    assert_eq!(tag_of("We saw minute changes .", "minute"), "JJ");
    assert_eq!(tag_of("Wait a minute .", "minute"), "NN");
}

/// misaki's reading of a POS-keyed gold entry (en.py `get_special_case` for `used`, then
/// `lookup`): the exact tag, else its parent (VERB, NOUN, ADV, ADJ), else DEFAULT.
fn misaki<'a>(entries: &HashMap<&str, &'a str>, word: &str, tag: &str, next: &str) -> &'a str {
    if word == "used" {
        return if matches!(tag, "VBD" | "JJ") && next == "to" {
            entries["VBD"]
        } else {
            entries["DEFAULT"]
        };
    }
    let parent = match tag {
        t if t.starts_with("VB") => "VERB",
        t if t.starts_with("NN") => "NOUN",
        t if t.starts_with("RB") => "ADV",
        t if t.starts_with("JJ") => "ADJ",
        t => t,
    };
    entries
        .get(tag)
        .or(entries.get(parent))
        .copied()
        .unwrap_or(entries["DEFAULT"])
}

/// The regression guard: 50 sentences from the homograph eval sets, tokenized by spaCy, each
/// with the reading its target word must get through misaki's lexicon (`guard.tsv`).
#[test]
fn guard_slice_reads_every_homograph_right() {
    let fixture = include_str!("guard.tsv");
    let field = |line: &'static str| line.split('\t').collect::<Vec<_>>();
    let gold: HashMap<&str, HashMap<&str, &str>> = fixture
        .lines()
        .filter(|l| l.starts_with("gold\t"))
        .map(|l| {
            (
                field(l)[1],
                field(l)[2]
                    .split(' ')
                    .filter_map(|e| e.split_once('='))
                    .collect(),
            )
        })
        .collect();
    let cases: Vec<_> = fixture
        .lines()
        .filter(|l| l.starts_with("case\t"))
        .map(field)
        .collect();
    let tagger = Perceptron::default();
    let mut wrong = vec![];
    for case in &cases {
        let (expected, at) = (case[1], case[2].parse::<usize>().unwrap());
        let tokens: Vec<&str> = case[3].split(' ').collect();
        let tag = tagger.tag(&tokens)[at].unwrap();
        let word = tokens[at].to_lowercase();
        let next = tokens
            .get(at + 1)
            .map_or(String::new(), |t| t.to_lowercase());
        let got = misaki(&gold[word.as_str()], &word, tag, &next);
        if got != expected {
            wrong.push(format!("{}: {tag} gives {got}, want {expected}", case[3]));
        }
    }
    assert_eq!(cases.len(), 50);
    // 48 of 50 at the time of writing; the 2 misses are tagger slips (`the truck collects
    // refuse`, `muscles contract and relax`). Fewer right means a change made readings worse.
    assert!(wrong.len() <= 2, "{} of 50 wrong: {wrong:#?}", wrong.len());
}

/// Tags a file for the homograph eval: lines of tab-separated tokens, each followed by a line of
/// spaCy's tags. Writes our tags, one line per sentence, and prints the agreement and the speed.
#[test]
#[ignore = "eval helper: HUSHPEN_TAGGER_IN and HUSHPEN_TAGGER_OUT"]
fn tag_file() {
    let input = std::fs::read_to_string(std::env::var("HUSHPEN_TAGGER_IN").unwrap()).unwrap();
    let lines: Vec<&str> = input.lines().collect();
    let started = std::time::Instant::now();
    let tagger = Perceptron::default();
    let load = started.elapsed();
    let (mut out, mut same, mut all) = (String::new(), 0, 0);
    let sentences: Vec<Vec<&str>> = lines
        .chunks(2)
        .map(|pair| pair[0].split('\t').collect())
        .collect();
    for (tokens, pair) in sentences.iter().zip(lines.chunks(2)) {
        let tags: Vec<Tag> = tagger.tag(tokens).into_iter().map(Option::unwrap).collect();
        same += tags
            .iter()
            .zip(pair[1].split('\t'))
            .filter(|(a, b)| **a == *b)
            .count();
        all += tags.len();
        out += &(tags.join("\t") + "\n");
    }
    std::fs::write(std::env::var("HUSHPEN_TAGGER_OUT").unwrap(), out).unwrap();
    let rounds = 20;
    let started = std::time::Instant::now();
    for _ in 0..rounds {
        for tokens in &sentences {
            std::hint::black_box(tagger.tag(tokens));
        }
    }
    let per = started.elapsed() / (rounds * sentences.len() as u32);
    let bytes = MODEL.len();
    println!(
        "load {load:?}, {per:?} per sentence, {:.1} MB of weights, {:.1}% of tags agree with spaCy",
        bytes as f64 / 1e6,
        100.0 * same as f64 / all as f64
    );
}
