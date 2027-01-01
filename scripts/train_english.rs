//! Rebuild the English classifier from Tatoeba contributors' sentences (CC BY 2.0 FR).
//! https://downloads.tatoeba.org/exports/sentences.tar.bz2, 2026-12-26, SHA256
//! 5bdb6e8c862f4b6e4e00625d94c9efee857dd82a2a3efcd358f518a0b4f8cec6
//! rustc -O scripts/train_english.rs -o tmp/train_english
//! tmp/train_english path/to/sentences.csv
#[path = "../crates/hushpen-core/src/language/features.rs"]
mod features;
use features::{SIZE, features};
use std::collections::{HashMap, HashSet};
use std::fs::{File, write};
use std::io::{BufRead, BufReader};

fn tokens(text: &str) -> Vec<usize> {
    let mut row = Vec::new();
    features(text, |index, _| row.push(index));
    row
}

fn main() {
    let excluded: HashSet<_> = include_str!("../crates/hushpen-core/examples/language_samples.txt")
        .lines()
        .map(tokens)
        .collect();
    let mut counts = HashMap::new();
    let mut data = Vec::new();
    let mut pairs = vec![[0u32; 2]; SIZE];
    let mut words = pairs.clone();
    let input = File::open(std::env::args().nth(1).unwrap()).unwrap();
    for line in BufReader::new(input).lines() {
        let line = line.unwrap();
        let mut fields = line.split('\t');
        let id: u64 = fields.next().unwrap().parse().unwrap();
        let lang = fields.next().unwrap();
        let text = fields.next().unwrap();
        let english = lang == "eng";
        if !text.contains(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let row = tokens(text);
        if row.len() < 3 || excluded.contains(&row) {
            continue;
        }
        features(text, |index, kind| match kind {
            features::Feature::Word(_) => words[index][english as usize] += 1,
            features::Feature::Pair => pairs[index][english as usize] += 1,
            _ => (),
        });
        let count = counts.entry(lang.to_owned()).or_insert(0);
        if *count >= if english { 600000 } else { 50000 } || text.len() > 160 {
            continue;
        }
        *count += 1;
        data.push((id.wrapping_mul(0x9e3779b97f4a7c15), english, row));
    }
    data.sort_unstable_by_key(|item| item.0);
    // Logistic regression with a low prior for English. Unseen words score zero.
    let mut weights = vec![0f64; SIZE];
    for rate in [0.1, 0.05, 0.025, 0.01] {
        for (_, english, row) in &data {
            let score = row.iter().map(|&i| weights[i]).sum::<f64>() - 5.0;
            let delta = rate * (f64::from(*english) - 1.0 / (1.0 + (-score).exp()));
            for &i in row {
                weights[i] += delta;
            }
        }
    }
    let bytes: Vec<_> = weights
        .iter()
        .map(|w| (w * 12.).round() as i8 as u8)
        .collect();
    write("crates/hushpen-core/src/language/english.bin", bytes).unwrap();
    // Back off to corpus frequencies for short inputs. Store three bitmaps
    // (common pairs, distinctive words, distinctive phrases), never the text.
    let mut seen = vec![0u8; 3 * SIZE / 8];
    for (index, &[other, en]) in pairs.iter().enumerate() {
        if en >= 10 && en > other {
            seen[index / 8] |= 1 << (index % 8);
        }
        if en >= 100 && en > other {
            seen[2 * SIZE / 8 + index / 8] |= 1 << (index % 8);
        }
        let [other, en] = words[index];
        if en >= 100 * (other + 1) {
            seen[SIZE / 8 + index / 8] |= 1 << (index % 8);
        }
    }
    write("crates/hushpen-core/src/language/context.bin", seen).unwrap();
}
