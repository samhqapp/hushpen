//! The uncased BERT WordPiece tokenizer of ELECTRA, for one word at a time.

use std::collections::HashMap;

/// The vocabulary of `google/electra-small-discriminator` (Apache-2.0), one token per line.
const VOCAB: &str = include_str!("vocab.txt");

pub const UNKNOWN: u32 = 100;
pub const START: u32 = 101;
pub const END: u32 = 102;
/// Longer pieces of a word are one unknown token.
const MAX_PIECE_CHARS: usize = 100;

pub struct Tokenizer {
    vocab: HashMap<&'static str, u32>,
}

impl Tokenizer {
    pub fn new() -> Self {
        Self {
            vocab: VOCAB.lines().zip(0..).collect(),
        }
    }

    /// Appends the ids of `word` (no white space in it) to `ids`.
    pub fn encode(&self, word: &str, ids: &mut Vec<u32>) {
        let mut piece = String::new();
        for c in word.chars().flat_map(char::to_lowercase) {
            if is_dropped(c) {
                continue;
            }
            if is_punctuation(c) {
                self.pieces(&piece, ids);
                piece.clear();
                self.pieces(c.encode_utf8(&mut [0; 4]), ids);
            } else {
                piece.push(strip_accent(c));
            }
        }
        self.pieces(&piece, ids);
    }

    /// Greedy longest match first.
    fn pieces(&self, token: &str, ids: &mut Vec<u32>) {
        if token.is_empty() {
            return;
        }
        if token.chars().count() > MAX_PIECE_CHARS {
            ids.push(UNKNOWN);
            return;
        }
        let first = ids.len();
        let mut start = 0;
        let mut candidate = String::new();
        while start < token.len() {
            let mut end = token.len();
            let found = loop {
                if token.is_char_boundary(end) {
                    candidate.clear();
                    if start > 0 {
                        candidate.push_str("##");
                    }
                    candidate.push_str(&token[start..end]);
                    if let Some(id) = self.vocab.get(candidate.as_str()) {
                        break Some(*id);
                    }
                }
                end -= 1;
                if end == start {
                    break None;
                }
            };
            let Some(id) = found else {
                ids.truncate(first);
                ids.push(UNKNOWN);
                return;
            };
            ids.push(id);
            start = end;
        }
    }
}

/// Control characters, invisible format characters, and combining accents.
fn is_dropped(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{fffd}' | '\u{feff}' | '\u{200b}'..='\u{200f}' | '\u{0300}'..='\u{036f}')
}

/// ASCII punctuation and symbols, and the punctuation blocks that transcripts can hold.
fn is_punctuation(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(c,
            '¡' | '§' | '«' | '¶' | '·' | '»' | '¿'
            | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{205e}'
            | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}'
            | '\u{ff01}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff20}')
}

/// The base letter of an accented lower case Latin letter.
fn strip_accent(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' => 'h',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(word: &str) -> Vec<u32> {
        let mut ids = Vec::new();
        Tokenizer::new().encode(word, &mut ids);
        ids
    }

    #[test]
    fn the_special_tokens_sit_at_their_ids() {
        let lines: Vec<&str> = VOCAB.lines().collect();
        assert_eq!(lines.len(), 30_522);
        assert_eq!(lines[UNKNOWN as usize], "[UNK]");
        assert_eq!(lines[START as usize], "[CLS]");
        assert_eq!(lines[END as usize], "[SEP]");
    }

    #[test]
    fn words_split_into_lower_case_pieces_and_punctuation() {
        assert_eq!(ids("Hello,"), [7592, 1010]);
        assert_eq!(ids("Café"), ids("cafe"));
        assert_eq!(ids("don't").len(), 3);
        assert_eq!(ids("embeddings"), [7861, 8270, 4667, 2015]);
        assert_eq!(ids(&"a".repeat(101)), [UNKNOWN]);
    }
}
