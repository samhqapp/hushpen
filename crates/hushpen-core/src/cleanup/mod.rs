//! Rule-based cleanup of the raw transcript. Pure text in, text out.

pub mod form;
pub mod guard;
mod mic_test;
mod names;
pub mod outcome;
pub mod pieces;
pub mod rules;
mod token;

pub use rules::{Options, clean};
use unicode_normalization::UnicodeNormalization;

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || unicode_normalization::char::is_combining_mark(c)
}

fn word_key(word: &str, keep_apostrophes: bool) -> String {
    word.nfc()
        .filter(|&c| word_char(c) || (keep_apostrophes && matches!(c, '\'' | '’')))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Match each output word to its input index in a longest common subsequence.
/// Skip the common prefix and bound the remaining table to 16 MiB. This also
/// bounds the shorter side (and every cell value) well below u16::MAX.
fn align(input: &[String], output: &[String]) -> Option<Vec<Option<usize>>> {
    let mut pairs = vec![None; output.len()];
    let prefix = input
        .iter()
        .zip(output)
        .take_while(|(a, b)| !a.is_empty() && a == b)
        .count();
    for (i, pair) in pairs[..prefix].iter_mut().enumerate() {
        *pair = Some(i);
    }
    let (a, b) = (&input[prefix..], &output[prefix..]);
    if a.is_empty() || b.is_empty() {
        return Some(pairs);
    }
    let stride = b.len() + 1;
    let cells = (a.len() + 1).checked_mul(stride)?;
    if cells > 8 * 1024 * 1024 {
        return None;
    }
    let mut kept = vec![0u16; cells];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let at = i * stride + j;
            kept[at] = if !a[i].is_empty() && a[i] == b[j] {
                kept[at + stride + 1] + 1
            } else {
                kept[at + stride].max(kept[at + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let at = i * stride + j;
        if !a[i].is_empty() && a[i] == b[j] {
            pairs[prefix + j] = Some(prefix + i);
            (i, j) = (i + 1, j + 1);
        } else if kept[at + stride] >= kept[at + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    Some(pairs)
}

#[cfg(test)]
mod tests;
