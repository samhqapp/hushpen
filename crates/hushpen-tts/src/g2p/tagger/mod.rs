//! Part-of-speech tags, so a homograph such as `read`, `live`, or `record` picks the right
//! lexicon entry. misaki gets its tags from spaCy `en_core_web_sm`; this is a pure Rust
//! averaged perceptron (Honnibal's design, the one in NLTK's `PerceptronTagger`) whose weights
//! were trained on public-domain books tagged by `en_core_web_sm` (MIT), so it gives the same
//! Penn Treebank tags. `train.rs` trains it; D-67 records the data and the numbers.

/// A Penn Treebank tag, as spaCy's `en_core_web_sm` gives misaki: `NN`, `VBD`, `JJ`...
pub type Tag = &'static str;

/// Gives a part of speech per token, so a homograph picks its POS-keyed lexicon entry.
// shortcut: defined here because the G2P port's hooks (pr/g2p-rules) have not landed; move it
// to `g2p` when they do.
pub trait Tagger: Send + Sync {
    /// One tag per token, in order; `None` keeps the pipeline's own guess. `tokens.len()` items.
    fn tag(&self, tokens: &[&str]) -> Vec<Option<Tag>>;
}

mod senses;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod train;

/// The tags of spaCy `en_core_web_sm`. The model file numbers its classes by this order.
pub const TAGS: [&str; 50] = [
    "$", "''", ",", "-LRB-", "-RRB-", ".", ":", "ADD", "AFX", "CC", "CD", "DT", "EX", "FW", "HYPH",
    "IN", "JJ", "JJR", "JJS", "LS", "MD", "NFP", "NN", "NNP", "NNPS", "NNS", "PDT", "POS", "PRP",
    "PRP$", "RB", "RBR", "RBS", "RP", "SYM", "TO", "UH", "VB", "VBD", "VBG", "VBN", "VBP", "VBZ",
    "WDT", "WP", "WP$", "WRB", "XX", "_SP", "``",
];

/// The weights: see [`Perceptron::from_bytes`] for the layout.
static MODEL: &[u8] = include_bytes!("model.bin");
const MAGIC: &[u8; 4] = b"HPT1";
/// The two tags before the first word, as Honnibal's tagger has them.
const START: [u8; 2] = [254, 255];
/// The number of features of one token.
const FEATURES: usize = 17;
/// Tokens that end a sentence: the tagger starts a fresh context after them.
const ENDS: [&str; 3] = [".", "!", "?"];

/// The averaged perceptron: for each feature hash, the weight it adds to some tags. It reads
/// the model bytes in place, so loading copies nothing and the bundled weights stay in the
/// binary's read-only pages.
pub struct Perceptron<'a> {
    /// Sorted feature hashes (u32 each).
    keys: &'a [u8],
    /// `starts[k]..starts[k + 1]` (u32 each) are the entries of `keys[k]`.
    starts: &'a [u8],
    /// The tag index of each entry.
    classes: &'a [u8],
    /// The weight of each entry (i16 each).
    weights: &'a [u8],
}

impl Default for Perceptron<'static> {
    fn default() -> Self {
        Self::from_bytes(MODEL).expect("the bundled tagger model is valid")
    }
}

fn u32_at(bytes: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([
        bytes[i * 4],
        bytes[i * 4 + 1],
        bytes[i * 4 + 2],
        bytes[i * 4 + 3],
    ])
}

impl<'a> Perceptron<'a> {
    /// Layout, little endian: `HPT1`, tag count (u32), feature count `n` (u32), entry count
    /// `m` (u32), `n` sorted hashes (u32), `n + 1` entry starts (u32), `m` tag indexes (u8),
    /// `m` weights (i16). The scale of the weights does not matter to the argmax.
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, String> {
        let mut at = 0;
        let mut take = |len: usize| {
            let piece = bytes
                .get(at..at + len)
                .ok_or("the tagger model is cut short")?;
            at += len;
            Ok::<_, String>(piece)
        };
        if take(4)? != MAGIC {
            return Err("not a tagger model".into());
        }
        let head = take(12)?;
        if u32_at(head, 0) as usize != TAGS.len() {
            return Err("the tagger model has another tag set".into());
        }
        let (n, m) = (u32_at(head, 1) as usize, u32_at(head, 2) as usize);
        let model = Self {
            keys: take(n * 4)?,
            starts: take((n + 1) * 4)?,
            classes: take(m)?,
            weights: take(m * 2)?,
        };
        // Class indexes are not scanned here (that would touch every page); `predict` scores
        // all 256 byte values and reads only the real tags.
        if u32_at(model.starts, n) as usize != m {
            return Err("the tagger model is inconsistent".into());
        }
        Ok(model)
    }

    /// The number of feature hashes that carry weights.
    pub fn features(&self) -> usize {
        self.keys.len() / 4
    }

    /// The tag index of each token, sentence by sentence.
    pub fn tag_indexes(&self, tokens: &[&str]) -> Vec<u8> {
        let mut out = Vec::with_capacity(tokens.len());
        let mut from = 0;
        while from < tokens.len() {
            let mut to = from;
            while to < tokens.len() && !ENDS.contains(&tokens[to]) {
                to += 1;
            }
            to = (to + 1).min(tokens.len());
            out.extend(self.sentence(&tokens[from..to]));
            from = to;
        }
        out
    }

    fn sentence(&self, tokens: &[&str]) -> Vec<u8> {
        let context = Context::new(tokens);
        let (mut prev, mut prev2) = (START[0], START[1]);
        (0..tokens.len())
            .map(|i| {
                let guess = self.predict(&context.features(i, prev, prev2));
                (prev2, prev) = (prev, guess);
                guess
            })
            .collect()
    }

    fn predict(&self, features: &[u32; FEATURES]) -> u8 {
        let mut scores = [0i32; 256];
        for &feature in features {
            let (mut lo, mut hi) = (0, self.features());
            while lo < hi {
                let mid = (lo + hi) / 2;
                match u32_at(self.keys, mid).cmp(&feature) {
                    std::cmp::Ordering::Less => lo = mid + 1,
                    std::cmp::Ordering::Greater => hi = mid,
                    std::cmp::Ordering::Equal => {
                        for j in
                            u32_at(self.starts, mid) as usize..u32_at(self.starts, mid + 1) as usize
                        {
                            let weight =
                                i16::from_le_bytes([self.weights[j * 2], self.weights[j * 2 + 1]]);
                            scores[self.classes[j] as usize] += i32::from(weight);
                        }
                        break;
                    }
                }
            }
        }
        argmax(&scores[..TAGS.len()])
    }
}

impl Tagger for Perceptron<'_> {
    fn tag(&self, tokens: &[&str]) -> Vec<Option<Tag>> {
        let mut tags: Vec<Tag> = self
            .tag_indexes(tokens)
            .iter()
            .map(|&i| TAGS[i as usize])
            .collect();
        senses::apply(tokens, &mut tags);
        tags.into_iter().map(Some).collect()
    }
}

/// The first highest score; training breaks ties the same way.
fn argmax<T: PartialOrd + Copy>(scores: &[T]) -> u8 {
    let mut best = 0;
    for (i, &score) in scores.iter().enumerate() {
        if score > scores[best] {
            best = i;
        }
    }
    best as u8
}

/// The normalized words of one sentence with two padding words on each side.
struct Context<'a> {
    raw: &'a [&'a str],
    words: Vec<String>,
}

impl<'a> Context<'a> {
    fn new(raw: &'a [&'a str]) -> Self {
        let words = ["-START-", "-START2-"]
            .into_iter()
            .map(str::to_owned)
            .chain(raw.iter().map(|word| normalize(word)))
            .chain(["-END-", "-END2-"].into_iter().map(str::to_owned))
            .collect();
        Self { raw, words }
    }

    /// Honnibal's features plus the shape of the word and two word pairs.
    fn features(&self, i: usize, prev: u8, prev2: u8) -> [u32; FEATURES] {
        let w = |offset: isize| self.words[(i as isize + 2 + offset) as usize].as_str();
        let raw = self.raw[i];
        let first = raw.chars().next().map_or(String::new(), String::from);
        [
            Hash::new(0).finish(),
            Hash::new(1).s(suffix(w(0), 3)).finish(),
            Hash::new(2).s(&first).finish(),
            Hash::new(3).b(prev).finish(),
            Hash::new(4).b(prev2).finish(),
            Hash::new(5).b(prev).b(prev2).finish(),
            Hash::new(6).s(w(0)).finish(),
            Hash::new(7).b(prev).s(w(0)).finish(),
            Hash::new(8).s(w(-1)).finish(),
            Hash::new(9).s(suffix(w(-1), 3)).finish(),
            Hash::new(10).s(w(-2)).finish(),
            Hash::new(11).s(w(1)).finish(),
            Hash::new(12).s(suffix(w(1), 3)).finish(),
            Hash::new(13).s(w(2)).finish(),
            Hash::new(14).s(shape(raw)).b(u8::from(i == 0)).finish(),
            Hash::new(15).s(w(0)).s(w(1)).finish(),
            Hash::new(16).s(w(-1)).s(w(0)).finish(),
        ]
    }
}

/// Honnibal's normalization: hyphenated words, years, and numbers fold into one word each.
fn normalize(word: &str) -> String {
    let first = word.chars().next();
    if word.contains('-') && first != Some('-') {
        "!HYPHEN".into()
    } else if word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit()) {
        "!YEAR".into()
    } else if first.is_some_and(|c| c.is_ascii_digit()) {
        "!DIGITS".into()
    } else {
        word.to_lowercase()
    }
}

/// The last `n` characters.
fn suffix(word: &str, n: usize) -> &str {
    let at = word.char_indices().rev().nth(n - 1).map_or(0, |(at, _)| at);
    &word[at..]
}

fn shape(word: &str) -> &'static str {
    let mut letters = word.chars().filter(|c| c.is_alphabetic());
    match letters.next() {
        None => "o",
        Some(c) if c.is_lowercase() => "x",
        Some(_) if word.chars().count() > 1 && letters.all(char::is_uppercase) => "XX",
        Some(_) => "Xx",
    }
}

/// FNV-1a over a template number and its parts, folded to 32 bits. Training and tagging share it,
/// so a rare collision is the same in both.
struct Hash(u64);

impl Hash {
    fn new(template: u8) -> Self {
        Self(0xcbf2_9ce4_8422_2325).b(template)
    }

    fn b(mut self, byte: u8) -> Self {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        self
    }

    fn s(mut self, text: &str) -> Self {
        for &byte in text.as_bytes() {
            self = self.b(byte);
        }
        self.b(0x1f)
    }

    fn finish(self) -> u32 {
        (self.0 ^ (self.0 >> 32)) as u32
    }
}
