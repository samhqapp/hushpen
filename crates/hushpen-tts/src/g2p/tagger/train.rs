//! Trains `model.bin`. The corpus is public-domain Project Gutenberg books tagged by spaCy
//! `en_core_web_sm` 3.8.0 (`make_corpus.py`): `word\tTAG` per line, a blank line between sentences.
//!
//! `HUSHPEN_TAGGER_CORPUS=/path/corpus.tsv HUSHPEN_TAGGER_FLOORS=512,1024 cargo test -p hushpen-tts
//! --release --lib train_tagger -- --ignored --nocapture`
//!
//! The last 5% of the sentences are held out and only scored. The bundled `model.bin` is
//! `model-512.bin`: 98.39% agreement with spaCy on the held-out 480 k tokens, 8.8 MB (floor 1
//! was 98.40% at 15 MB, floor 1024 98.28% at 3.3 MB). About 8 minutes on a Linux server.

use super::{Context, FEATURES, Perceptron, START, TAGS, argmax};
use std::collections::HashMap;

const ITERATIONS: usize = 6;

struct Entry {
    class: u8,
    weight: f32,
    total: f64,
    stamp: u64,
}

#[derive(Default)]
struct Model {
    weights: HashMap<u32, Vec<Entry>>,
    step: u64,
}

impl Model {
    fn predict(&self, features: &[u32; FEATURES]) -> u8 {
        let mut scores = [0f32; TAGS.len()];
        for feature in features {
            for entry in self.weights.get(feature).into_iter().flatten() {
                scores[entry.class as usize] += entry.weight;
            }
        }
        argmax(&scores)
    }

    fn update(&mut self, truth: u8, guess: u8, features: &[u32; FEATURES]) {
        self.step += 1;
        if truth == guess {
            return;
        }
        let step = self.step;
        for &feature in features {
            let entries = self.weights.entry(feature).or_default();
            for (class, change) in [(truth, 1.0), (guess, -1.0)] {
                let at = match entries.iter().position(|e| e.class == class) {
                    Some(at) => at,
                    None => {
                        entries.push(Entry {
                            class,
                            weight: 0.0,
                            total: 0.0,
                            stamp: step,
                        });
                        entries.len() - 1
                    }
                };
                let e = &mut entries[at];
                e.total += (step - e.stamp) as f64 * f64::from(e.weight);
                e.stamp = step;
                e.weight += change;
            }
        }
    }

    /// The averaged weights, quantized to i16 with weights under `floor` steps dropped.
    fn export(&self, floor: i32) -> Vec<u8> {
        let step = self.step as f64;
        let mut rows: Vec<(u32, Vec<(u8, f64)>)> = self
            .weights
            .iter()
            .map(|(&key, entries)| {
                let avg = entries
                    .iter()
                    .map(|e| {
                        (
                            e.class,
                            (e.total + (step - e.stamp as f64) * f64::from(e.weight)) / step,
                        )
                    })
                    .collect();
                (key, avg)
            })
            .collect();
        let max = rows
            .iter()
            .flat_map(|(_, r)| r.iter().map(|(_, w)| w.abs()))
            .fold(0.0, f64::max);
        let scale = 32767.0 / max;
        rows.sort_by_key(|(key, _)| *key);
        let (mut keys, mut starts, mut classes, mut weights) = (vec![], vec![0u32], vec![], vec![]);
        for (key, row) in rows {
            let kept: Vec<(u8, i16)> = row
                .into_iter()
                .map(|(class, w)| (class, (w * scale).round() as i16))
                .filter(|(_, q)| i32::from(*q).abs() >= floor.max(1))
                .collect();
            if kept.is_empty() {
                continue;
            }
            keys.push(key);
            for (class, q) in kept {
                classes.push(class);
                weights.push(q);
            }
            starts.push(classes.len() as u32);
        }
        let mut out = b"HPT1".to_vec();
        for n in [TAGS.len(), keys.len(), classes.len()] {
            out.extend((n as u32).to_le_bytes());
        }
        out.extend(keys.iter().flat_map(|k| k.to_le_bytes()));
        out.extend(starts.iter().flat_map(|k| k.to_le_bytes()));
        out.extend(&classes);
        out.extend(weights.iter().flat_map(|w| w.to_le_bytes()));
        out
    }
}

type Sentence = (Vec<String>, Vec<u8>);

fn read(path: &str) -> Vec<Sentence> {
    let text = std::fs::read_to_string(path).expect("read the corpus");
    text.split("\n\n")
        .filter_map(|block| {
            let (words, tags): (Vec<String>, Vec<u8>) = block
                .lines()
                .filter_map(|line| {
                    let (word, tag) = line.split_once('\t')?;
                    let tag = TAGS
                        .iter()
                        .position(|t| *t == tag)
                        .unwrap_or_else(|| panic!("tag {tag}"));
                    Some((word.to_owned(), tag as u8))
                })
                .unzip();
            (!words.is_empty()).then_some((words, tags))
        })
        .collect()
}

#[test]
#[ignore = "trains the model from a corpus file"]
fn train_tagger() {
    let path = std::env::var("HUSHPEN_TAGGER_CORPUS").expect("HUSHPEN_TAGGER_CORPUS");
    let floors: Vec<i32> = std::env::var("HUSHPEN_TAGGER_FLOORS").map_or(vec![1], |f| {
        f.split(',').map(|f| f.parse().unwrap()).collect()
    });
    let mut sentences = read(&path);
    let held = sentences.split_off(sentences.len() * 95 / 100);
    let mut model = Model::default();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    for iteration in 0..ITERATIONS {
        let (mut right, mut all) = (0, 0);
        for (words, tags) in &sentences {
            let raw: Vec<&str> = words.iter().map(String::as_str).collect();
            let context = Context::new(&raw);
            let (mut prev, mut prev2) = (START[0], START[1]);
            for (i, &truth) in tags.iter().enumerate() {
                let features = context.features(i, prev, prev2);
                let guess = model.predict(&features);
                model.update(truth, guess, &features);
                (prev2, prev) = (prev, guess);
                right += usize::from(guess == truth);
                all += 1;
            }
        }
        println!(
            "iteration {iteration}: {:.2}% of {all} tokens",
            100.0 * right as f64 / all as f64
        );
        // Fisher-Yates with xorshift, so runs repeat.
        for i in (1..sentences.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            sentences.swap(i, (seed % (i as u64 + 1)) as usize);
        }
    }
    // Weights under `floor` steps of the i16 scale are dropped. Each floor writes
    // `model-<floor>.bin`; the one picked is renamed to `model.bin`.
    for floor in floors {
        let bytes = model.export(floor);
        let tagger = Perceptron::from_bytes(&bytes).unwrap();
        let (mut right, mut all) = (0, 0);
        for (words, tags) in &held {
            let raw: Vec<&str> = words.iter().map(String::as_str).collect();
            let got = tagger.sentence(&raw);
            right += got.iter().zip(tags).filter(|(a, b)| a == b).count();
            all += tags.len();
        }
        println!(
            "floor {floor}, held out: {:.2}% of {all} tokens agree with spaCy; {} features, {} bytes",
            100.0 * right as f64 / all as f64,
            tagger.features(),
            bytes.len()
        );
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/g2p/tagger");
        std::fs::write(format!("{dir}/model-{floor}.bin"), bytes).unwrap();
    }
}
