// Shared with scripts/train_english.rs. Hash words and adjacent word pairs into
// a fixed table so an unknown word cannot veto a sentence or grow a dictionary.
pub const SIZE: usize = 1 << 19;

#[derive(Clone, Copy, PartialEq)]
pub enum Feature {
    Trigram,
    Word(bool),
    Pair,
}

pub fn features(text: &str, mut emit: impl FnMut(usize, Feature)) {
    let mut previous: Option<u32> = None;
    for word in text.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’') {
        let word = word.trim_matches(['\'', '’']);
        if word.is_empty() {
            continue;
        }
        let mut hash = 2166136261u32;
        let mut gram = 32u32;
        for c in word.chars() {
            let c = if c == '’' {
                '\''
            } else if word == "I" {
                c
            } else {
                c.to_ascii_lowercase()
            };
            hash = (hash ^ c as u32).wrapping_mul(16777619);
            gram = ((gram << 8) | c as u32) & 0xffffff;
            if gram > 65535 {
                emit(
                    gram.wrapping_mul(0x9e3779b9) as usize >> 13,
                    Feature::Trigram,
                );
            }
        }
        emit(
            (((gram << 8) | 32) & 0xffffff).wrapping_mul(0x9e3779b9) as usize >> 13,
            Feature::Trigram,
        );
        emit(
            hash as usize % SIZE,
            Feature::Word(word.starts_with(char::is_uppercase)),
        );
        if let Some(last) = previous {
            let pair = last.wrapping_mul(0x9e3779b9) ^ hash;
            emit(pair.wrapping_mul(0x9e3779b9) as usize >> 13, Feature::Pair);
        }
        previous = Some(hash);
    }
}
