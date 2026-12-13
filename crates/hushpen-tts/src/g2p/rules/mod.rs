//! The rules around the lexicon: text cleanup, tokens, misaki's subtokens, numbers, clock times,
//! and the last resort for a word nothing else knows.

pub(crate) mod numbers;
pub(crate) mod tokenize;

use crate::g2p::lexicon::Lexicon;

/// Typographic apostrophes and the minus sign become the plain ones the lexicon reads.
pub(crate) fn fold(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{02bc}' => '\'',
        '\u{2212}' => '-',
        '\u{00a0}' => ' ',
        other => other,
    }
}

/// A Latin letter with a mark as the plain letter: the lexicon has `cafe`, not `café`.
pub(crate) fn plain_letter(c: char) -> char {
    match c {
        'à'..='å' => 'a',
        'À'..='Å' => 'A',
        'ç' => 'c',
        'Ç' => 'C',
        'è'..='ë' => 'e',
        'È'..='Ë' => 'E',
        'ì'..='ï' => 'i',
        'Ì'..='Ï' => 'I',
        'ñ' => 'n',
        'Ñ' => 'N',
        'ò'..='ö' => 'o',
        'Ò'..='Ö' => 'O',
        'ù'..='ü' => 'u',
        'Ù'..='Ü' => 'U',
        'ý' | 'ÿ' => 'y',
        'Ý' => 'Y',
        other => other,
    }
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '‘' | '’')
}

/// misaki's `subtokenize` regex, by hand:
/// `^['‘’]+|\p{Lu}(?=\p{Lu}\p{Ll})|(?:^-)?(?:\d?[,.]?\d)+|[-_]+|['‘’]{2,}|`
/// `\p{L}*?(?:['‘’]\p{L})*?\p{Ll}(?=\p{Lu})|\p{L}+(?:['‘’]\p{L})*|[^-_\p{L}'‘’\d]|['‘’]+$`
pub(crate) fn subtokenize(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let n = chars.len();
    let at = |i: usize| chars.get(i).copied();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let c = chars[i];
        let end = if i == 0 && is_apostrophe(c) {
            Some(chars.iter().take_while(|&&c| is_apostrophe(c)).count())
        } else if c.is_uppercase()
            && at(i + 1).is_some_and(char::is_uppercase)
            && at(i + 2).is_some_and(char::is_lowercase)
        {
            Some(i + 1)
        } else if let Some(end) = number_end(&chars, i) {
            Some(end)
        } else if c == '-' || c == '_' {
            Some(
                i + chars[i..]
                    .iter()
                    .take_while(|&&c| c == '-' || c == '_')
                    .count(),
            )
        } else if is_apostrophe(c) && at(i + 1).is_some_and(is_apostrophe) {
            Some(i + chars[i..].iter().take_while(|&&c| is_apostrophe(c)).count())
        } else if let Some(end) = lower_before_upper(&chars, i) {
            Some(end)
        } else if c.is_alphabetic() {
            let mut end = i + chars[i..].iter().take_while(|c| c.is_alphabetic()).count();
            while at(end).is_some_and(is_apostrophe) && at(end + 1).is_some_and(char::is_alphabetic)
            {
                end += 2;
            }
            Some(end)
        } else if !c.is_alphabetic() && !is_apostrophe(c) && !c.is_ascii_digit() {
            Some(i + 1)
        } else if is_apostrophe(c) && chars[i..].iter().all(|&c| is_apostrophe(c)) {
            Some(n)
        } else {
            None
        };
        match end {
            Some(end) if end > i => {
                out.push(chars[i..end].iter().collect());
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

/// `(?:^-)?(?:\d?[,.]?\d)+`: digits with single commas or points between, ending in a digit.
fn number_end(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start;
    if i == 0 && chars.first() == Some(&'-') {
        i += 1;
    }
    let mut end = None;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            i += 1;
            end = Some(i);
        } else if (c == ',' || c == '.') && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
            i += 1;
        } else {
            break;
        }
    }
    end
}

/// `\p{L}*?(?:['‘’]\p{L})*?\p{Ll}(?=\p{Lu})`: the shortest run of letters that ends in a lower
/// case letter just before an upper case one (`i` of `iPhone`, `mac` of `macOS`).
fn lower_before_upper(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start;
    while i < chars.len() {
        let c = chars[i];
        if c.is_alphabetic() {
            if c.is_lowercase() && chars.get(i + 1).is_some_and(|n| n.is_uppercase()) {
                return Some(i + 1);
            }
            i += 1;
        } else if is_apostrophe(c)
            && i > start
            && chars.get(i + 1).is_some_and(|n| n.is_alphabetic())
        {
            i += 1;
        } else {
            return None;
        }
    }
    None
}

/// espeak's number words, as misaki's espeak fallback writes them: `0`..`19`, then the tens.
const ESPEAK_US: [&str; 24] = [
    "zˈiəɹO",
    "wˈʌn",
    "tˈu",
    "θɹˈi",
    "fˈɔɹ",
    "fˈIv",
    "sˈɪks",
    "sˈɛvən",
    "ˈAt",
    "nˈIn",
    "tˈɛn",
    "ɪlˈɛvən",
    "twˈɛlv",
    "θˈɜɹtin",
    "fˈɔɹtin",
    "fˈɪftin",
    "sˈɪkstin",
    "sˈɛvəntˌin",
    "ˈAtin",
    "nˈIntin",
    "twˈɛnti",
    "θˈɜɹTi",
    "fˈɔɹTi",
    "fˈɪfti",
];
const ESPEAK_GB: [&str; 24] = [
    "zˈiəɹQ",
    "wˈɒn",
    "tˈuː",
    "θɹˈiː",
    "fˈɔː",
    "fˈIv",
    "sˈɪks",
    "sˈɛvən",
    "ˈAt",
    "nˈIn",
    "tˈɛn",
    "ɪlˈɛvən",
    "twˈɛlv",
    "θˈɜːtiːn",
    "fˈɔːtiːn",
    "fˈɪftiːn",
    "sˈɪkstiːn",
    "sˈɛvəntˌiːn",
    "ˈAtiːn",
    "nˈIntiːn",
    "twˈɛnti",
    "θˈɜːti",
    "fˈɔːti",
    "fˈɪfti",
];

/// A clock time such as `7:45`, read as misaki's espeak fallback reads it: `sˈɛvən:fˈɔɹTi fˈIv`
/// (`9:00` is `nine:zero zero`, `5:05` `five:zero five`).
pub(crate) fn clock(text: &str, british: bool) -> Option<String> {
    let (hour, minute) = text.split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if !digits(hour) || hour.len() > 2 || minute.len() != 2 || !digits(minute) {
        return None;
    }
    let (hour, minute): (usize, usize) = (hour.parse().ok()?, minute.parse().ok()?);
    if hour > 23 || minute > 59 {
        return None;
    }
    let words = if british { &ESPEAK_GB } else { &ESPEAK_US };
    let say = |n: usize| match n {
        0..=19 => words[n].to_owned(),
        _ if n.is_multiple_of(10) => words[18 + n / 10].to_owned(),
        _ => format!("{} {}", words[18 + n / 10], words[n % 10]),
    };
    let minutes = if minute < 10 {
        format!("{} {}", words[0], words[minute])
    } else {
        say(minute)
    };
    Some(format!("{}:{minutes}", say(hour)))
}

/// The last resort for a word no lexicon, rule, or model knows: the fewest lexicon words of two
/// letters or more that make it up (`hush` and `pen` for `hushpen`), else its letters.
pub(crate) fn last_resort(lexicon: &Lexicon, word: &str) -> String {
    let plain: String = word.chars().map(plain_letter).collect();
    if plain != word
        && let Some(ps) = lexicon.lookup(&plain, "", None, None)
    {
        return ps;
    }
    if !plain.chars().any(char::is_alphabetic) {
        return String::new();
    }
    if let Some(ps) = doubled_or_contracted(lexicon, &plain) {
        return ps;
    }
    if let Some(ps) = split(lexicon, &plain.to_lowercase()) {
        return ps;
    }
    // espeak reads a mixed-case word such as `PhD` piece by piece: `Ph` then `D`.
    let parts = subtokenize(&plain);
    if parts.len() > 1 {
        let spelled: Vec<String> = parts
            .iter()
            .filter_map(|p| {
                lexicon
                    .lookup(p, "", None, None)
                    .or_else(|| lexicon.letters(p))
            })
            .collect();
        return spelled.join(" ");
    }
    lexicon.letters(&plain).unwrap_or_default()
}

/// What espeak does with a word misaki's stems miss: a doubled consonant before `-ed` or
/// `-ing` (`tipped` is `tip` + `t`, `jamming` `jam` + `ɪŋ`), and a contraction of a known word
/// (`that'll` in the British lexicon, which only has `that`).
fn doubled_or_contracted(lexicon: &Lexicon, word: &str) -> Option<String> {
    let lower = word.to_lowercase();
    let stem_of = |rest: &str| {
        let mut tail = rest.chars().rev();
        let (last, before) = (tail.next()?, tail.next()?);
        let doubled = last == before && !"aeiouyslz".contains(last) && rest.len() >= 3;
        doubled.then(|| lexicon.lookup(&rest[..rest.len() - 1], "", None, None))?
    };
    if let Some(rest) = lower.strip_suffix("ed") {
        return lexicon.ed_ending(stem_of(rest));
    }
    if let Some(rest) = lower.strip_suffix("ing") {
        return lexicon.ing_ending(stem_of(rest));
    }
    let (base, ending) = lower.split_at(lower.rfind('\'')?);
    // espeak stresses the base, as in `ðˈatᵊl`; an unknown base (`Patel's`) gets the last resort.
    let base = if lexicon.is_known(base) {
        lexicon.lookup(base, "", Some(2.0), None)
    } else {
        Some(last_resort(lexicon, base)).filter(|ps| !ps.is_empty())
    };
    match ending {
        "'s" => lexicon.s_ending(base),
        "'d" => lexicon.ed_ending(base),
        "'ll" => base.map(|b| format!("{b}ᵊl")),
        "'ve" => base.map(|b| format!("{b}v")),
        _ => None,
    }
}

const MAX_SPLIT_LETTERS: usize = 32;

fn split(lexicon: &Lexicon, word: &str) -> Option<String> {
    let chars: Vec<char> = word.chars().collect();
    let count = chars.len();
    if count > MAX_SPLIT_LETTERS || !chars.iter().all(char::is_ascii_alphabetic) {
        return None;
    }
    // best[end] is the fewest pieces that cover chars[..end], with the start of the last one.
    let mut best: Vec<Option<(usize, usize)>> = vec![None; count + 1];
    best[0] = Some((0, 0));
    for end in 2..=count {
        for start in 0..=end - 2 {
            let Some((pieces, _)) = best[start] else {
                continue;
            };
            let better = best[end].is_none_or(|(known, _)| pieces + 1 < known);
            if better && lexicon.has_word(&chars[start..end].iter().collect::<String>()) {
                best[end] = Some((pieces + 1, start));
            }
        }
    }
    best[count]?;
    let mut pieces = Vec::new();
    let mut end = count;
    while end > 0 {
        let (_, start) = best[end]?;
        let piece: String = chars[start..end].iter().collect();
        pieces.push(lexicon.lookup(&piece, "", None, None)?);
        end = start;
    }
    pieces.reverse();
    // One word: only the last piece keeps a primary stress.
    let last = pieces.len() - 1;
    for piece in &mut pieces[..last] {
        *piece = piece.replace('ˈ', "ˌ");
    }
    Some(pieces.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtokens_match_misaki() {
        let cut = |w: &str| subtokenize(w).join("|");
        assert_eq!(cut("iPhone"), "i|Phone");
        assert_eq!(cut("PhD"), "Ph|D");
        assert_eq!(cut("45.99"), "45.99");
        assert_eq!(cut("-5"), "-5");
        assert_eq!(cut("don't"), "don't");
        assert_eq!(cut("o'clock"), "o'c|lock");
        assert_eq!(cut("7:45"), "7|:|45");
        assert_eq!(cut("1990s"), "1990|s");
        assert_eq!(cut("JSONData"), "JSONData");
        assert_eq!(cut("'90s"), "'|90|s");
        assert_eq!(cut("well-known"), "well|-|known");
    }

    #[test]
    fn clock_times_read_as_espeak_does() {
        assert_eq!(clock("7:45", false).as_deref(), Some("sˈɛvən:fˈɔɹTi fˈIv"));
        assert_eq!(clock("9:00", false).as_deref(), Some("nˈIn:zˈiəɹO zˈiəɹO"));
        assert_eq!(clock("12:15", false).as_deref(), Some("twˈɛlv:fˈɪftin"));
        assert_eq!(
            clock("23:15", false).as_deref(),
            Some("twˈɛnti θɹˈi:fˈɪftin")
        );
        assert_eq!(clock("3:13", true).as_deref(), Some("θɹˈiː:θˈɜːtiːn"));
        assert_eq!(clock("25:00", false), None);
    }

    #[test]
    fn an_unknown_name_keeps_its_split_before_an_ending() {
        let lexicon = Lexicon::get(false);
        let name = last_resort(lexicon, "Okafor");
        assert!(!name.is_empty() && !name.contains("ˈO kˈA"), "{name}");
        assert_eq!(last_resort(lexicon, "Okafor's"), format!("{name}z"));
        // A name the built-in list knows keeps its reading before the ending.
        assert_eq!(last_resort(lexicon, "Patel's"), "pətˈɛlz");
    }
}
