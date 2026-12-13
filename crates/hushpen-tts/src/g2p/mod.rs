//! Text to Kokoro phonemes, ported from misaki (hexgrad/misaki 0.9.4 `en.py`, Apache-2.0), the
//! front end the official Kokoro pipeline uses.
//!
//! The pipeline: normalize → tokenize (spaCy-like tokens with a rule tag) → [`Tagger`] →
//! per-token lexicon lookup with misaki's rules → [`OovModel`] for what no lexicon knows →
//! one phoneme string.

/// A Penn Treebank tag, as spaCy's `en_core_web_sm` gives misaki: `NN`, `NNP`, `VB`, `VBD`,
/// `VBN`, `VBP`, `VBZ`, `JJ`, `RB`, `IN`, `DT`, `PRP`, `TO`, `CD`, `.`, `,`, `$`, `HYPH`...
pub type Tag = &'static str;

/// Our own noun tag for the sense misaki's lexicon lacks: `lead` the metal (lˈɛd) and `row`
/// an argument (ɹˈW). A tagger gives it; the lexicon reads it as a noun.
pub const OTHER_SENSE: Tag = "NN-SENSE2";

/// Gives a part of speech per token, so a homograph picks its lexicon entry: misaki's lexicon
/// keys variants by tag (`VBD` and `VBN` for `read` as ɹˈɛd, `VBP` and `DEFAULT` for ɹˈid;
/// `NOUN` for the noun `record`, `VERB` for the verb).
pub trait Tagger: Send + Sync {
    /// One tag per token, in order: the tokens of the whole text as the pipeline cut them
    /// (words, the pieces of a contraction such as `do` and `n't`, numbers, and punctuation).
    /// `None` keeps the pipeline's own guess for that token. Must return `tokens.len()` items.
    fn tag(&self, tokens: &[&str]) -> Vec<Option<Tag>>;
}

/// Phonemes for a word no lexicon and no rule knows, such as the name `Patel`.
pub trait OovModel: Send + Sync {
    /// The phonemes of `word` in misaki's alphabet with stress marks (`pətˈɛl`), or `None`.
    /// `word` is the text of one whitespace-joined group, such as `Patel's`. A flap `ɾ` or a
    /// glottal stop `ʔ` may appear; the pipeline writes them as `T` and `t` for Kokoro v1.0.
    fn phonemes(&self, word: &str) -> Option<String>;
}

/// One model shared by the American and the British pipeline.
impl<T: OovModel + ?Sized> OovModel for std::sync::Arc<T> {
    fn phonemes(&self, word: &str) -> Option<String> {
        (**self).phonemes(word)
    }
}

/// The default model for unknown words: none, so the pipeline spells or splits them.
pub struct NoOov;

impl OovModel for NoOov {
    fn phonemes(&self, _word: &str) -> Option<String> {
        None
    }
}

mod lexicon;
pub mod oov;
mod rules;
pub mod tagger;

use lexicon::{CONSONANTS, Lexicon, PRIMARY, VOWELS, apply_stress, stress_weight};
use rules::tokenize;

/// The marks that end a sentence; Kokoro reads each sentence as one piece.
const ENDS: [char; 4] = ['.', '!', '?', '…'];
/// A sentence needs this many words before an end mark closes it.
const MIN_WORDS: usize = 3;
/// A sentence longer than this many phonemes is cut between words.
const MAX_PHONEMES: usize = 300;
const SUBTOKEN_JUNKS: &str = "',-._‘’/";
const PUNCTS: &str = ";:,.!?—…\"“”";
const NON_QUOTE_PUNCTS: &str = ";:,.!?—…";
const PUNCT_TAGS: [&str; 11] = [
    ".", ",", "-LRB-", "-RRB-", "``", "\"\"", "''", ":", "$", "#", "NFP",
];
/// Rule tags a [`Tagger`] does not override.
const RULE_TAGS: [&str; 5] = ["CD", "TO", "POS", "RP", "HYPH"];
/// The Penn tags spaCy's English model gives, so a tag from outside maps to a `Tag`.
const PENN: [&str; 50] = [
    ".", ",", "-LRB-", "-RRB-", "``", "\"\"", "''", ":", "$", "#", "NFP", "ADD", "AFX", "CC", "CD",
    "DT", "EX", "FW", "HYPH", "IN", "JJ", "JJR", "JJS", "LS", "MD", "NIL", "NN", "NNP", "NNPS",
    "NNS", "PDT", "POS", "PRP", "PRP$", "RB", "RBR", "RBS", "RP", "SYM", "TO", "UH", "VB", "VBD",
    "VBG", "VBN", "VBP", "VBZ", "WDT", "WP", "WRB",
];

/// The `Tag` for a Penn tag written as text, or `None` for one spaCy does not give.
pub fn penn_tag(tag: &str) -> Option<Tag> {
    PENN.iter().find(|t| **t == tag).copied()
}

/// One token on its way through misaki's pipeline (its `MToken`).
#[derive(Clone)]
pub(crate) struct Token {
    text: String,
    tag: Tag,
    /// A space follows.
    ws: bool,
    alias: Option<&'static str>,
    phonemes: Option<String>,
    currency: Option<char>,
    is_head: bool,
    prespace: bool,
}

impl Token {
    fn new(text: String, tag: Tag, ws: bool) -> Self {
        Self {
            text,
            tag,
            ws,
            alias: None,
            phonemes: None,
            currency: None,
            is_head: true,
            prespace: false,
        }
    }
}

/// What the following words tell a word: whether the next sound is a vowel (`None` before a
/// mark or the end) and whether the next word is `to`.
#[derive(Clone, Copy, Default)]
pub(crate) struct Ctx {
    future_vowel: Option<bool>,
    future_to: bool,
}

/// misaki `merge_tokens`: tokens with no space between them as one.
fn merge(tokens: &[Token], unknown: Option<&str>) -> Token {
    let mut text = String::new();
    for (i, tk) in tokens.iter().enumerate() {
        text.push_str(&tk.text);
        if tk.ws && i + 1 < tokens.len() {
            text.push(' ');
        }
    }
    let weight = |tk: &Token| -> usize {
        tk.text
            .chars()
            .map(|c| if c.to_lowercase().eq([c]) { 1 } else { 2 })
            .sum()
    };
    let mut tag = tokens[0].tag;
    let mut best = weight(&tokens[0]);
    for tk in &tokens[1..] {
        if weight(tk) > best {
            best = weight(tk);
            tag = tk.tag;
        }
    }
    let phonemes = unknown.map(|unk| {
        let mut ps = String::new();
        for tk in tokens {
            if tk.prespace
                && !ps.is_empty()
                && !ps.ends_with(char::is_whitespace)
                && tk.phonemes.as_deref().is_some_and(|p| !p.is_empty())
            {
                ps.push(' ');
            }
            ps.push_str(tk.phonemes.as_deref().unwrap_or(unk));
        }
        ps
    });
    let last = tokens.last().expect("a group has tokens");
    Token {
        text,
        tag,
        ws: last.ws,
        alias: None,
        phonemes,
        currency: tokens.iter().filter_map(|tk| tk.currency).max(),
        is_head: tokens[0].is_head,
        prespace: tokens[0].prespace,
    }
}

enum Item {
    One(Token),
    Group(Vec<Token>),
}

/// misaki `retokenize`: misaki's subtokens, punctuation as phonemes, money units, and groups of
/// subtokens with no space between them.
fn retokenize(tokens: Vec<Token>) -> Vec<Item> {
    let mut words: Vec<Item> = Vec::new();
    let mut currency: Option<char> = None;
    let next_tags: Vec<Tag> = tokens.iter().skip(1).map(|tk| tk.tag).chain([""]).collect();
    for (i, token) in tokens.into_iter().enumerate() {
        let mut tks: Vec<Token> = if token.alias.is_none() && token.phonemes.is_none() {
            rules::subtokenize(&token.text)
                .into_iter()
                .map(|t| Token::new(t, token.tag, false))
                .collect()
        } else {
            Vec::new()
        };
        if tks.is_empty() {
            tks.push(token.clone());
        }
        let count = tks.len();
        tks[count - 1].ws = token.ws;
        let texts: Vec<String> = tks.iter().map(|tk| tk.text.clone()).collect();
        for (j, mut tk) in tks.into_iter().enumerate() {
            let first = tk.text.chars().next();
            if tk.alias.is_some() || tk.phonemes.is_some() {
            } else if tk.tag == "$"
                && first.is_some_and(|c| lexicon::CURRENCIES.iter().any(|(s, ..)| *s == c))
                && tk.text.chars().count() == 1
            {
                currency = first;
                tk.phonemes = Some(String::new());
            } else if tk.tag == ":" && (tk.text == "-" || tk.text == "–") {
                tk.phonemes = Some("—".to_owned());
            } else if PUNCT_TAGS.contains(&tk.tag)
                && !tk.text.chars().all(|c| c.is_ascii_alphabetic())
            {
                tk.phonemes = Some(match tk.tag {
                    "-LRB-" => "(".to_owned(),
                    "-RRB-" => ")".to_owned(),
                    "``" => "“".to_owned(),
                    "\"\"" | "''" => "”".to_owned(),
                    _ => tk.text.chars().filter(|c| PUNCTS.contains(*c)).collect(),
                });
            } else if currency.is_some() {
                if tk.tag != "CD" {
                    currency = None;
                } else if j + 1 == count && next_tags[i] != "CD" {
                    tk.currency = currency;
                }
            } else if 0 < j && j + 1 < count && tk.text == "2" {
                let around = [texts[j - 1].chars().last(), texts[j + 1].chars().next()];
                if around.iter().all(|c| c.is_some_and(char::is_alphabetic)) {
                    tk.alias = Some("to");
                }
            }
            if tk.alias.is_some() || tk.phonemes.is_some() {
                words.push(Item::One(tk));
            } else if let Some(Item::Group(group)) = words.last_mut()
                && !group.last().is_some_and(|last| last.ws)
            {
                tk.is_head = false;
                group.push(tk);
            } else if tk.ws {
                words.push(Item::One(tk));
            } else {
                words.push(Item::Group(vec![tk]));
            }
        }
    }
    words
        .into_iter()
        .map(|w| match w {
            Item::Group(mut g) if g.len() == 1 => Item::One(g.remove(0)),
            w => w,
        })
        .collect()
}

/// misaki `token_context`.
fn token_context(ctx: Ctx, ps: Option<&str>, token: &Token) -> Ctx {
    let mut vowel = ctx.future_vowel;
    if let Some(ps) = ps
        && let Some(c) = ps
            .chars()
            .find(|&c| VOWELS.contains(c) || CONSONANTS.contains(c) || NON_QUOTE_PUNCTS.contains(c))
    {
        vowel = (!NON_QUOTE_PUNCTS.contains(c)).then(|| VOWELS.contains(c));
    }
    let future_to = matches!(token.text.as_str(), "to" | "To")
        || (token.text == "TO" && matches!(token.tag, "TO" | "IN"));
    Ctx {
        future_vowel: vowel,
        future_to,
    }
}

fn is_digit_char(c: char) -> bool {
    c.is_ascii_digit()
}

/// misaki `resolve_tokens`: spaces between the pieces of a group, and one primary stress in a
/// compound such as `heart-to-heart`.
fn resolve_tokens(tokens: &mut [Token]) {
    let mut text = String::new();
    for (i, tk) in tokens.iter().enumerate() {
        text.push_str(&tk.text);
        if tk.ws && i + 1 < tokens.len() {
            text.push(' ');
        }
    }
    let kinds: std::collections::HashSet<u8> = text
        .chars()
        .filter(|c| !SUBTOKEN_JUNKS.contains(*c))
        .map(|c| {
            if c.is_alphabetic() {
                0
            } else if is_digit_char(c) {
                1
            } else {
                2
            }
        })
        .collect();
    let prespace = text.contains(' ') || text.contains('/') || kinds.len() > 1;
    let count = tokens.len();
    for (i, tk) in tokens.iter_mut().enumerate() {
        if tk.phonemes.is_none() {
            if i == count - 1
                && tk.text.chars().count() == 1
                && NON_QUOTE_PUNCTS.contains(tk.text.as_str())
            {
                tk.phonemes = Some(tk.text.clone());
            } else if tk.text.chars().all(|c| SUBTOKEN_JUNKS.contains(c)) {
                tk.phonemes = Some(String::new());
            }
        } else if i > 0 {
            tk.prespace = prespace;
        }
    }
    if prespace {
        return;
    }
    let mut indices: Vec<(bool, usize, usize)> = tokens
        .iter()
        .enumerate()
        .filter_map(|(i, tk)| {
            let ps = tk.phonemes.as_deref().filter(|p| !p.is_empty())?;
            Some((ps.contains(PRIMARY), stress_weight(ps), i))
        })
        .collect();
    if indices.len() == 2 && tokens[indices[0].2].text.chars().count() == 1 {
        let i = indices[1].2;
        let ps = tokens[i].phonemes.take().unwrap_or_default();
        tokens[i].phonemes = Some(apply_stress(&ps, Some(-0.5)));
        return;
    }
    let primaries = indices.iter().filter(|(p, ..)| *p).count();
    if indices.len() < 2 || primaries <= indices.len().div_ceil(2) {
        return;
    }
    indices.sort();
    for &(_, _, i) in &indices[..indices.len() / 2] {
        let ps = tokens[i].phonemes.take().unwrap_or_default();
        tokens[i].phonemes = Some(apply_stress(&ps, Some(-0.5)));
    }
}

/// Text to Kokoro phonemes with misaki's rules and lexicons.
pub struct G2p {
    british: bool,
    lexicon: &'static Lexicon,
    tagger: Box<dyn Tagger>,
    oov: Box<dyn OovModel>,
}

impl G2p {
    /// American (`british: false`) or British English, with the bundled tagger (D-67) and no
    /// unknown-word model.
    pub fn new(british: bool) -> Self {
        Self::with_hooks(
            british,
            Box::new(tagger::Perceptron::default()),
            Box::new(NoOov),
        )
    }

    pub fn with_hooks(british: bool, tagger: Box<dyn Tagger>, oov: Box<dyn OovModel>) -> Self {
        Self {
            british,
            lexicon: Lexicon::get(british),
            tagger,
            oov,
        }
    }

    /// The tokens of `text` with their rule tags, then the tagger's.
    fn tokens(&self, text: &str) -> Vec<Token> {
        let text: String = text.chars().map(rules::fold).collect();
        let pieces = tokenize::tokenize(&text);
        let mut tags = tokenize::tags(&pieces);
        let texts: Vec<&str> = pieces.iter().map(|(t, _)| t.as_str()).collect();
        let better = self.tagger.tag(&texts);
        debug_assert_eq!(
            better.len(),
            texts.len(),
            "a tagger returns one tag per token"
        );
        for ((tag, better), text) in tags.iter_mut().zip(better).zip(&texts) {
            // The rules settle numbers, `to`, possessives, `log-in`'s `in`, punctuation,
            // acronyms (`IT`, `WHO`), `6 am`, and `that` as spaCy does (the tagger reads `-5` as
            // `:` and `IT` as `PRP`); the tagger settles the other words.
            let acronym = text.len() > 1 && text.chars().all(|c| c.is_ascii_uppercase());
            if let Some(better) = better
                && !RULE_TAGS.contains(tag)
                && !PUNCT_TAGS.contains(tag)
                && !acronym
                && !matches!(*text, "that" | "That" | "am")
            {
                *tag = better;
            }
        }
        pieces
            .into_iter()
            .zip(tags)
            .map(|((text, ws), tag)| Token::new(text, tag, ws))
            .collect()
    }

    /// misaki's phoneme string for `text`, as `G2P.__call__` returns it.
    pub fn phonemes(&self, text: &str) -> String {
        self.join(self.run(self.tokens(text)))
    }

    /// The phonemes of tokens cut and tagged elsewhere (text, Penn tag, space after), such as
    /// spaCy's: the rules alone, for measuring them.
    pub fn phonemes_of_tokens(&self, tokens: &[(&str, &str, bool)]) -> String {
        let tokens = tokens
            .iter()
            .map(|(text, tag, ws)| {
                let text: String = text.chars().map(rules::fold).collect();
                Token::new(text, penn_tag(tag).unwrap_or(""), *ws)
            })
            .collect();
        self.join(self.run(tokens))
    }

    fn join(&self, tokens: Vec<Token>) -> String {
        let mut out = String::new();
        for tk in tokens {
            out.push_str(tk.phonemes.as_deref().unwrap_or(""));
            if tk.ws {
                out.push(' ');
            }
        }
        out.trim_end().to_owned()
    }

    /// The phonemes of `text` as sentences for Kokoro: an end mark closes a sentence of three
    /// words or more, a long one is cut between words, and a mark before the first word of a
    /// sentence is dropped.
    pub fn sentences(&self, text: &str) -> Vec<String> {
        let mut done = Vec::new();
        let mut current = String::new();
        let (mut words, mut phonemes) = (0, 0);
        let mut flush = |current: &mut String, words: &mut usize, phonemes: &mut usize| {
            let sentence = current.trim();
            if *words > 0 && !sentence.is_empty() {
                done.push(sentence.to_owned());
            }
            current.clear();
            (*words, *phonemes) = (0, 0);
        };
        for tk in self.run(self.tokens(text)) {
            let ps = tk.phonemes.unwrap_or_default();
            if ps.is_empty() {
                if tk.ws && !current.is_empty() && !current.ends_with(' ') {
                    current.push(' ');
                }
                continue;
            }
            let count = ps.chars().count();
            let is_word = ps
                .chars()
                .any(|c| !PUNCTS.contains(c) && !"()“”—".contains(c) && !c.is_whitespace());
            if is_word {
                if words > 0 && phonemes + count > MAX_PHONEMES {
                    flush(&mut current, &mut words, &mut phonemes);
                }
                words += 1;
            } else if words == 0 {
                continue;
            }
            current.push_str(&ps);
            phonemes += count + 1;
            if tk.ws {
                current.push(' ');
            }
            if !is_word && ps.contains(ENDS) && words >= MIN_WORDS {
                flush(&mut current, &mut words, &mut phonemes);
            }
        }
        flush(&mut current, &mut words, &mut phonemes);
        done
    }

    /// misaki `G2P.__call__` after tokenizing: phonemes for every token, last to first.
    fn run(&self, tokens: Vec<Token>) -> Vec<Token> {
        let lexicon = self.lexicon;
        let mut items = retokenize(tokens);
        let mut ctx = Ctx::default();
        for item in items.iter_mut().rev() {
            match item {
                Item::One(w) => {
                    if w.phonemes.is_none() {
                        w.phonemes = lexicon.token(w, &ctx).or_else(|| self.unknown(w));
                    }
                    ctx = token_context(ctx, w.phonemes.as_deref(), w);
                }
                Item::Group(w) => {
                    ctx = self.group(w, ctx);
                }
            }
        }
        let mut out: Vec<Token> = items
            .into_iter()
            .map(|item| match item {
                Item::One(tk) => tk,
                Item::Group(g) => merge(&g, Some("")),
            })
            .collect();
        for tk in &mut out {
            if let Some(ps) = &mut tk.phonemes
                && ps.contains(['ɾ', 'ʔ'])
            {
                *ps = ps.replace('ɾ', "T").replace('ʔ', "t");
            }
        }
        out
    }

    /// What misaki's espeak fallback would give for a token no rule knows: a clock time, the
    /// unknown-word model, or the last resort.
    fn unknown(&self, tk: &Token) -> Option<String> {
        let word = tk.alias.unwrap_or(tk.text.as_str());
        rules::clock(word, self.british)
            .or_else(|| self.oov.phonemes(word))
            .or_else(|| Some(rules::last_resort(self.lexicon, word)))
    }

    /// The group loop of misaki `G2P.__call__`: the longest known run of subtokens from the
    /// right, then the rest.
    fn group(&self, w: &mut [Token], mut ctx: Ctx) -> Ctx {
        let lexicon = self.lexicon;
        let (mut left, mut right) = (0, w.len());
        while left < right {
            let span = &w[left..right];
            let found = if span
                .iter()
                .any(|tk| tk.alias.is_some() || tk.phonemes.is_some())
            {
                None
            } else {
                let tk = merge(span, None);
                lexicon.token(&tk, &ctx).map(|ps| (ps, tk))
            };
            if let Some((ps, tk)) = found {
                ctx = token_context(ctx, Some(&ps), &tk);
                w[left].phonemes = Some(ps);
                for x in &mut w[left + 1..right] {
                    x.phonemes = Some(String::new());
                }
                right = left;
                left = 0;
            } else if left + 1 < right {
                left += 1;
            } else {
                right -= 1;
                if w[right].phonemes.is_none() {
                    if w[right].text.chars().all(|c| SUBTOKEN_JUNKS.contains(c)) {
                        w[right].phonemes = Some(String::new());
                    } else {
                        // misaki hands the whole group to its fallback and keeps no context.
                        let whole = merge(w, None);
                        w[0].phonemes = self.unknown(&whole);
                        for x in &mut w[1..] {
                            x.phonemes = Some(String::new());
                        }
                        return ctx;
                    }
                }
                left = 0;
            }
        }
        resolve_tokens(w);
        ctx
    }
}

#[cfg(test)]
mod tests;
