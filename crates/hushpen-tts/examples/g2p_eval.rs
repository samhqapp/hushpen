//! Phoneme error rate of the misaki port against misaki itself, by category.
//!
//! `cargo run --release -p hushpen-tts --example g2p_eval -- misaki.tsv [text|spacy] [gb] [-v|-a]
//! [--oov <libonnxruntime>]` reads the reference from `tmp/g2p-eval/reference.py` (category,
//! sentence, misaki phonemes, misaki without fallback, spaCy tokens as `text/TAG/space`). `text`
//! runs the whole pipeline; `spacy` feeds spaCy's own tokens and tags, to measure the rules alone.
//! `-v` prints misses, `-a` every line.

use hushpen_tts::g2p::G2p;
use hushpen_tts::g2p::oov::NeuralOov;
use hushpen_tts::g2p::tagger::Perceptron;
use std::collections::BTreeMap;
use std::time::Instant;

/// Edit distance between two phoneme strings, spaces left out.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().filter(|c| !c.is_whitespace()).collect();
    let b: Vec<char> = b.chars().filter(|c| !c.is_whitespace()).collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(x != y)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().expect("the misaki.tsv path");
    let spacy = args.iter().any(|a| a == "spacy");
    let verbose = args.iter().any(|a| a == "-v");
    let every = args.iter().any(|a| a == "-a");
    let loading = Instant::now();
    let british = args.iter().any(|a| a == "gb");
    // `--oov <libonnxruntime>`: the unknown-word model, as the worker runs it.
    let g2p = match args.iter().position(|a| a == "--oov") {
        Some(i) => G2p::with_hooks(
            british,
            Box::new(Perceptron::default()),
            Box::new(NeuralOov::load(std::path::Path::new(&args[i + 1])).expect("the model")),
        ),
        None => G2p::new(british),
    };
    g2p.phonemes("warm up");
    println!(
        "lexicon load: {:.0} ms",
        loading.elapsed().as_secs_f64() * 1000.0
    );
    let text = std::fs::read_to_string(path).expect("the reference file");
    // `--ours <file>`: phonemes made elsewhere, one line per reference line (such as master's).
    let given: Option<Vec<String>> = args.iter().position(|a| a == "--ours").map(|i| {
        let file = std::fs::read_to_string(&args[i + 1]).expect("the --ours file");
        file.lines().map(str::to_owned).collect()
    });
    let mut by_category: BTreeMap<String, (usize, usize, usize, usize)> = BTreeMap::new();
    let mut spent = std::time::Duration::ZERO;
    for (n, line) in text.lines().enumerate() {
        let cols: Vec<&str> = line.split('\t').collect();
        let [category, sentence, reference, _, tokens] = cols[..] else {
            continue;
        };
        let start = Instant::now();
        let ours = if let Some(given) = &given {
            given[n].clone()
        } else if spacy {
            let tokens: Vec<(&str, &str, bool)> = tokens
                .split(' ')
                .filter_map(|t| {
                    let (rest, ws) = t.rsplit_once('/')?;
                    let (text, tag) = rest.rsplit_once('/')?;
                    Some((text, tag, ws == "1"))
                })
                .collect();
            g2p.phonemes_of_tokens(&tokens)
        } else {
            g2p.phonemes(sentence)
        };
        spent += start.elapsed();
        let errors = distance(&ours, reference);
        let length = reference.chars().filter(|c| !c.is_whitespace()).count();
        let entry = by_category.entry(category.to_owned()).or_default();
        entry.0 += errors;
        entry.1 += length;
        entry.2 += 1;
        entry.3 += usize::from(errors == 0);
        if verbose && errors > 0 || every {
            println!("{category}: {sentence}\n  misaki: {reference}\n  ours:   {ours}");
        }
    }
    let (mut errors, mut length, mut lines, mut exact) = (0, 0, 0, 0);
    println!(
        "{:<14} {:>7} {:>6} {:>8}",
        "category", "PER %", "lines", "exact"
    );
    for (category, (e, l, n, x)) in &by_category {
        println!(
            "{category:<14} {:>7.2} {n:>6} {x:>8}",
            100.0 * *e as f64 / *l as f64
        );
        (errors, length, lines, exact) = (errors + e, length + l, lines + n, exact + x);
    }
    println!(
        "{:<14} {:>7.2} {lines:>6} {exact:>8}",
        "all",
        100.0 * errors as f64 / length as f64
    );
    println!(
        "time per sentence: {:.3} ms",
        spent.as_secs_f64() * 1000.0 / lines as f64
    );
}
