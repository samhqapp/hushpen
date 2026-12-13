//! Text to tokens the way spaCy's English tokenizer cuts them for misaki (prefixes, suffixes,
//! infixes, and its exceptions for contractions and abbreviations), and a rule tag per token
//! that stands in for spaCy's tagger where misaki reads the tag.

use crate::g2p::Tag;

/// Abbreviations spaCy keeps whole with their periods.
const KEEP: [&str; 60] = [
    "a.m.", "p.m.", "Adm.", "Bros.", "co.", "Co.", "Corp.", "D.C.", "Dr.", "e.g.", "E.g.", "E.G.",
    "Gen.", "Gov.", "i.e.", "I.e.", "I.E.", "Inc.", "Jr.", "Ltd.", "Md.", "Messrs.", "Mo.",
    "Mont.", "Mr.", "Mrs.", "Ms.", "Ph.D.", "Prof.", "Rep.", "Rev.", "Sen.", "St.", "vs.", "v.s.",
    "Jan.", "Feb.", "Mar.", "Apr.", "Jun.", "Jul.", "Aug.", "Sep.", "Sept.", "Oct.", "Nov.",
    "Dec.", "U.S.", "U.S", "U.K.", "Mt.", "Sr.", "Ave.", "o'clock", "O'clock", "ma'am", "Ma'am",
    "'em", "'cause", "y'know",
];
/// The words before `n't` that spaCy cuts off (`ca` of `can't`, `wo` of `won't`).
const NT_BASES: [&str; 22] = [
    "ai", "are", "ca", "could", "dare", "did", "does", "do", "had", "has", "have", "is", "might",
    "must", "need", "ought", "sha", "should", "was", "were", "wo", "would",
];
/// The words before `'ll`, `'re`, `'ve`, `'d`, and `'m` that spaCy cuts off.
const PRONOUNS: [&str; 24] = [
    "i", "you", "he", "she", "it", "we", "they", "who", "what", "where", "when", "why", "how",
    "there", "that", "this", "these", "those", "here", "could", "would", "should", "might", "must",
];
/// Words spaCy splits in two with no apostrophe.
const SPLITS: [(&str, usize); 4] = [("cannot", 3), ("gonna", 3), ("gotta", 3), ("wanna", 3)];
const UNITS: [&str; 41] = [
    "km", "km²", "km³", "m", "m²", "m³", "dm", "cm", "mm", "ha", "µm", "nm", "yd", "in", "ft",
    "kg", "g", "mg", "µg", "t", "lb", "oz", "m/s", "km/h", "kmh", "mph", "hPa", "Pa", "mbar", "mb",
    "MB", "kb", "KB", "gb", "GB", "tb", "TB", "T", "G", "M", "%",
];
const CURRENCY: &str = "$£€¥฿₽₹₩₪₫₱₴₺";
/// spaCy's `LIST_PUNCT` and `LIST_QUOTES` (one character each).
const PUNCT: &str = ",:;!?¿¡()[]{}<>_#*&·\"”“`‘´’‚„»«'";
const NUMBER_WORDS: [&str; 33] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
    "thousand",
    "million",
    "billion",
    "trillion",
];

/// One token and whether a space follows it.
pub(crate) type Piece = (String, bool);

/// spaCy's cut of `text`.
pub(crate) fn tokenize(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    for chunk in text.split_whitespace() {
        let start = out.len();
        split_chunk(chunk, &mut out);
        for piece in &mut out[start..] {
            piece.1 = false;
        }
        if let Some(last) = out.last_mut() {
            last.1 = true;
        }
    }
    if let Some(last) = out.last_mut() {
        last.1 = false;
    }
    out
}

fn push(out: &mut Vec<Piece>, s: &str) {
    if !s.is_empty() {
        out.push((s.to_owned(), false));
    }
}

/// spaCy's exceptions: the pieces of `s` when it is one, as byte cut points.
fn special(s: &str) -> Option<Vec<usize>> {
    if KEEP.contains(&s) {
        return Some(vec![]);
    }
    let lower = s.to_lowercase();
    if lower.len() == 2
        && lower.ends_with('.')
        && lower.starts_with(|c: char| c.is_ascii_lowercase())
        && s == lower
    {
        return Some(vec![]);
    }
    if let Some(base) = lower.strip_suffix("n't")
        && NT_BASES.contains(&base)
    {
        return Some(vec![base.len()]);
    }
    for ending in ["'ll", "'re", "'ve", "'d", "'m"] {
        if let Some(base) = lower.strip_suffix(ending)
            && PRONOUNS.contains(&base)
        {
            return Some(vec![base.len()]);
        }
    }
    if lower == "y'all" {
        return Some(vec![2]);
    }
    if let Some((_, at)) = SPLITS.iter().find(|(word, _)| *word == lower) {
        return Some(vec![*at]);
    }
    // `5pm`, `11a.m.`: the hour and the period.
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    if (1..=2).contains(&digits)
        && s[..digits]
            .parse::<u8>()
            .is_ok_and(|h| (1..=12).contains(&h))
        && ["am", "pm", "a.m.", "p.m."].contains(&&s[digits..])
    {
        return Some(vec![digits]);
    }
    None
}

fn push_special(out: &mut Vec<Piece>, s: &str, cuts: &[usize]) {
    let mut from = 0;
    for &at in cuts {
        push(out, &s[from..at]);
        from = at;
    }
    push(out, &s[from..]);
}

fn ellipsis_at_start(s: &str) -> usize {
    if s.starts_with('…') {
        return '…'.len_utf8();
    }
    let dots = s.chars().take_while(|&c| c == '.').count();
    if dots >= 2 { dots } else { 0 }
}

fn prefix_len(s: &str) -> usize {
    let dots = ellipsis_at_start(s);
    if dots > 0 {
        return dots;
    }
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return 0;
    };
    let next = chars.next();
    if "§%=—–".contains(first)
        || PUNCT.contains(first)
        || CURRENCY.contains(first)
        || (first == '+' && !next.is_some_and(|c| c.is_ascii_digit()))
    {
        first.len_utf8()
    } else {
        0
    }
}

fn suffix_len(s: &str) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let Some(&last) = chars.last() else {
        return 0;
    };
    let before = |k: usize| (n > k).then(|| chars[n - 1 - k]);
    let mut best = 0;
    // `\.\.+$` and `…$`
    if last == '…' {
        best = last.len_utf8();
    }
    let dots = chars.iter().rev().take_while(|&&c| c == '.').count();
    if dots >= 2 {
        best = best.max(dots);
    }
    if PUNCT.contains(last) || last == '—' || last == '–' {
        best = best.max(last.len_utf8());
    }
    if matches!(last, 's' | 'S') && matches!(before(1), Some('\'' | '’')) {
        best = best.max(1 + before(1).map_or(0, char::len_utf8));
    }
    let digit_before = |len: usize| {
        let cut = &s[..s.len() - len];
        cut.ends_with(|c: char| c.is_ascii_digit())
    };
    if last == '+' && digit_before(1) {
        best = best.max(1);
    }
    if CURRENCY.contains(last) && digit_before(last.len_utf8()) {
        best = best.max(last.len_utf8());
    }
    for unit in UNITS {
        if s.len() > unit.len() && s.ends_with(unit) && digit_before(unit.len()) {
            best = best.max(unit.len());
        }
    }
    if last == '.' {
        let prev = before(1);
        let ok = prev.is_some_and(|c| {
            c.is_ascii_digit() || c.is_lowercase() || "%²-+".contains(c) || PUNCT.contains(c)
        }) || (prev.is_some_and(char::is_uppercase)
            && before(2).is_some_and(char::is_uppercase))
            || (prev.is_some_and(|c| "FfCcKk".contains(c)) && before(2) == Some('°'));
        if ok {
            best = best.max(1);
        }
    }
    best
}

/// spaCy's infixes of `s`: byte ranges to cut out as tokens of their own.
fn infixes(s: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let at = |i: usize| chars.get(i).map(|&(_, c)| c);
    let quote = |c: char| "'\"”“`‘´’‚„»«".contains(c);
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let prev = i.checked_sub(1).and_then(at);
        let next = at(i + 1);
        let arithmetic = prev.is_some_and(|p| p.is_ascii_digit())
            && "+-*^".contains(c)
            && next.is_some_and(|n| n.is_ascii_digit() || n == '-');
        let stop_between = c == '.'
            && prev.is_some_and(|p| p.is_lowercase() || quote(p))
            && next.is_some_and(|n| n.is_uppercase() || quote(n));
        let comma_between = c == ','
            && prev.is_some_and(char::is_alphabetic)
            && next.is_some_and(char::is_alphabetic);
        let len = if c == '.' && next == Some('.') {
            chars[i..].iter().take_while(|&&(_, c)| c == '.').count()
        } else if c == '…' || arithmetic || stop_between || comma_between {
            1
        } else if prev.is_some_and(|p| p.is_alphabetic() || p.is_ascii_digit())
            && "-–—~".contains(c)
        {
            let run = chars[i..]
                .iter()
                .take_while(|&&(_, d)| d == c && c == '-')
                .count()
                .max(1);
            if at(i + run).is_some_and(char::is_alphabetic) {
                run
            } else {
                0
            }
        } else if prev.is_some_and(|p| p.is_alphabetic() || p.is_ascii_digit())
            && ":<>=/".contains(c)
            && next.is_some_and(char::is_alphabetic)
        {
            1
        } else {
            0
        };
        if len > 0 && i > 0 {
            let end = chars.get(i + len).map_or(s.len(), |&(b, _)| b);
            found.push((chars[i].0, end));
            i += len;
        } else {
            i += 1;
        }
    }
    found
}

fn is_url(s: &str) -> bool {
    s.contains("://") || s.starts_with("www.")
}

/// spaCy `Tokenizer._split_affixes` and `_attach_tokens` for one whitespace-free chunk.
fn split_chunk(chunk: &str, out: &mut Vec<Piece>) {
    if let Some(cuts) = special(chunk) {
        push_special(out, chunk, &cuts);
        return;
    }
    let mut s = chunk;
    let mut prefixes = Vec::new();
    let mut suffixes = Vec::new();
    let mut found: Option<Vec<usize>> = None;
    let mut last = usize::MAX;
    while !s.is_empty() && s.len() != last {
        if special(s).is_some() {
            break;
        }
        last = s.len();
        let pre = prefix_len(s);
        if pre > 0 && special(&s[pre..]).is_some_and(|_| s.len() > pre) {
            prefixes.push(&s[..pre]);
            s = &s[pre..];
            break;
        }
        let suf = suffix_len(&s[pre..]);
        if suf > 0 && s.len() > suf && special(&s[..s.len() - suf]).is_some() {
            suffixes.push(&s[s.len() - suf..]);
            s = &s[..s.len() - suf];
            break;
        }
        if pre > 0 && suf > 0 && pre + suf <= s.len() {
            prefixes.push(&s[..pre]);
            suffixes.push(&s[s.len() - suf..]);
            s = &s[pre..s.len() - suf];
        } else if pre > 0 {
            prefixes.push(&s[..pre]);
            s = &s[pre..];
        } else if suf > 0 {
            suffixes.push(&s[s.len() - suf..]);
            s = &s[..s.len() - suf];
        }
        if special(s).is_some() {
            break;
        }
    }
    for p in prefixes {
        push(out, p);
    }
    if let Some(cuts) = special(s) {
        found = Some(cuts);
    }
    if let Some(cuts) = found {
        push_special(out, s, &cuts);
    } else if is_url(s) {
        push(out, s);
    } else {
        let mut from = 0;
        for (start, end) in infixes(s) {
            push(out, &s[from..start]);
            push(out, &s[start..end]);
            from = end;
        }
        push(out, &s[from..]);
    }
    for p in suffixes.into_iter().rev() {
        push(out, p);
    }
}

fn is_word_start(c: char) -> bool {
    c.is_alphabetic()
}

const DETERMINERS: [&str; 10] = [
    "a", "an", "the", "this", "these", "those", "each", "every", "all", "some",
];
const POSSESSIVES: [&str; 7] = ["my", "your", "his", "her", "its", "our", "their"];
/// Words that often follow a noun phrase.
const NOUN_BEFORE: [&str; 16] = [
    "of", "is", "was", "are", "were", "has", "had", "in", "on", "for", "to", "and", "that", "with",
    "will", "can",
];
const VERB_BEFORE: [&str; 16] = [
    "to", "will", "would", "can", "could", "should", "must", "may", "might", "shall", "do", "does",
    "did", "n't", "please", "let's",
];

/// A part of speech for an open-class word from its neighbours, so a homograph such as `record`
/// or `live` picks its lexicon entry when no tagger is set: a verb after a subject pronoun, a
/// modal, or `to`, or at the start of a command; a noun after a determiner; an adjective after
/// a form of `be`.
fn open_word(
    lower: &str,
    prev: Option<&str>,
    prev_tag: Option<Tag>,
    next: Option<&str>,
    sentence_start: bool,
) -> Tag {
    // `Oliver lives in`: a name and then a verb.
    let after_name = prev.is_some_and(|p| p.starts_with(char::is_uppercase) && p.len() > 2)
        && prev_tag == Some("NNP");
    if after_name
        && lower.ends_with('s')
        && next.is_some_and(|n| n.starts_with(char::is_alphabetic))
    {
        return "VBZ";
    }
    let prev = prev.map(str::to_lowercase);
    let prev = prev.as_deref();
    let next = next.map(str::to_lowercase);
    if prev.is_some_and(|p| VERB_BEFORE.contains(&p)) {
        return "VB";
    }
    match prev {
        Some("i" | "you" | "we" | "they" | "people" | "children") => return "VBP",
        Some("he" | "she" | "it") => return if lower.ends_with('s') { "VBZ" } else { "VBD" },
        Some("is" | "are" | "was" | "were" | "be" | "been" | "am") => return "JJ",
        Some(p) if POSSESSIVES.contains(&p) => return "NN",
        _ => {}
    }
    // `the record.`, `the use of`, `the sow fed`; not `a close friend`.
    let ends_phrase = next.as_deref().is_none_or(|n| {
        !n.starts_with(char::is_alphabetic)
            || NOUN_BEFORE.contains(&n)
            || (n.len() >= 3 && n.ends_with("ed"))
    });
    if prev_tag == Some("DT") && ends_phrase {
        return "NN";
    }
    if sentence_start
        && next
            .as_deref()
            .is_some_and(|n| DETERMINERS.contains(&n) || POSSESSIVES.contains(&n))
    {
        return "VB";
    }
    ""
}

/// The rule tags misaki reads, by token: punctuation, `$`, `CD` for numbers, closed-class words,
/// and `NNP` for capitalized words inside a sentence and acronyms.
pub(crate) fn tags(pieces: &[Piece]) -> Vec<Tag> {
    let mut out: Vec<Tag> = Vec::with_capacity(pieces.len());
    let mut sentence_start = true;
    for (i, (text, ws)) in pieces.iter().enumerate() {
        let prev_ws = i == 0 || pieces[i - 1].1;
        let next = pieces.get(i + 1).map(|(t, _)| t.as_str());
        let prev = i.checked_sub(1).map(|j| pieces[j].0.as_str());
        let lower = text.to_lowercase();
        let first = text.chars().next().unwrap_or(' ');
        let tag: Tag = match text.as_str() {
            "." | "!" | "?" => ".",
            "," => ",",
            ";" | ":" | "—" | "–" | "…" => ":",
            s if s.len() > 1 && s.chars().all(|c| c == '.') => ":",
            "-" | "--" if prev_ws && *ws => ":",
            "-" | "--" | "~" => {
                let around_digits = prev.is_some_and(|p| p.ends_with(|c: char| c.is_ascii_digit()))
                    && next.is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
                if around_digits { "SYM" } else { "HYPH" }
            }
            "'" | "’" if !prev_ws && *ws && prev.is_some_and(|p| p.ends_with(['s', 'S'])) => {
                "POS"
            }
            "\"" | "“" | "”" | "'" | "‘" | "’" | "`" => {
                let opening = text == "“" || text == "‘" || (prev_ws && !*ws && next.is_some());
                if opening { "``" } else { "''" }
            }
            "(" | "[" | "{" => "-LRB-",
            ")" | "]" | "}" => "-RRB-",
            "#" => "#",
            "%" => "NN",
            "&" => "CC",
            "'s" | "’s" => {
                if next.is_some_and(|n| n.starts_with(|c: char| c.is_alphabetic()))
                    && prev.is_some_and(|p| PRONOUNS.contains(&p.to_lowercase().as_str()))
                {
                    "VBZ"
                } else {
                    "POS"
                }
            }
            "n't" => "RB",
            "'ll" | "'d" => "MD",
            "'m" | "'re" | "'ve" => "VBP",
            _ if text.chars().count() == 1 && CURRENCY.contains(first) => "$",
            _ if text.chars().any(|c| c.is_ascii_digit()) => "CD",
            _ if NUMBER_WORDS.contains(&lower.as_str()) => "CD",
            _ if !is_word_start(first) => "SYM",
            _ if text.chars().count() > 1 && text.chars().all(|c| !c.is_lowercase()) => "NNP",
            _ if !sentence_start && first.is_uppercase() && lower != "i" => "NNP",
            _ => match lower.as_str() {
                "that" => {
                    let clause = next.is_some_and(|n| {
                        let n = n.to_lowercase();
                        PRONOUNS[..7].contains(&n.as_str()) || DETERMINERS.contains(&n.as_str())
                    });
                    // `that long`, `that much`: an adverb, read weak.
                    let degree = next.is_some_and(|n| {
                        [
                            "long", "much", "many", "far", "big", "bad", "good", "hard", "easy",
                        ]
                        .contains(&n.to_lowercase().as_str())
                    });
                    if clause {
                        "IN"
                    } else if degree {
                        "RB"
                    } else {
                        "DT"
                    }
                }
                d if DETERMINERS.contains(&d) => "DT",
                "in" if !prev_ws && prev.is_some_and(|p| p == "-") => "RP",
                "i" | "you" | "he" | "she" | "it" | "we" | "they" | "me" | "him" | "us"
                | "them" => "PRP",
                "to" => "TO",
                "in" | "on" | "at" | "by" | "for" | "with" | "from" | "of" | "about" | "into"
                | "over" | "under" | "before" | "after" | "around" | "per" | "vs" | "vs."
                | "than" | "until" | "since" | "during" | "without" | "between" => "IN",
                "am" | "pm" if prev.is_some_and(|p| p.ends_with(|c: char| c.is_ascii_digit())) => {
                    "NN"
                }
                "am" | "are" => "VBP",
                "is" | "has" => "VBZ",
                "was" | "were" => "VBD",
                "used" if next == Some("to") => "VBD",
                "and" | "or" | "but" => "CC",
                _ => open_word(&lower, prev, out.last().copied(), next, sentence_start),
            },
        };
        sentence_start = matches!(tag, "." | "``" | ":")
            && (sentence_start || tag == "." || text == "…")
            || (sentence_start && matches!(tag, "``" | "-LRB-"));
        out.push(tag);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> String {
        tokenize(text)
            .into_iter()
            .map(|(t, ws)| if ws { format!("{t}_") } else { t })
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn cuts_like_spacy() {
        assert_eq!(cut("I don't know."), "I_|do|n't_|know|.");
        assert_eq!(
            cut("Dr. Patel's $45.99 bill."),
            "Dr._|Patel|'s_|$|45.99_|bill|."
        );
        assert_eq!(
            cut("A well-known 10-20% rise, e.g. (NASA)."),
            "A_|well|-|known_|10|-|20|%_|rise|,_|e.g._|(|NASA|)|."
        );
        assert_eq!(
            cut("We'll meet at 3:30pm... \"Ok\""),
            "We|'ll_|meet_|at_|3:30pm|..._|\"|Ok|\""
        );
        assert_eq!(cut("It's 5pm, can't wait"), "It|'s_|5|pm|,_|ca|n't_|wait");
    }
}
