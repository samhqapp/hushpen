//! Text to Kokoro phonemes, ported from misaki (hexgrad/misaki 0.9.4 `en.py`, Apache-2.0), the
//! front end the official Kokoro pipeline uses.
//!
//! The pipeline: normalize → tokenize (spaCy-like tokens with a rule tag) → [`Tagger`] →
//! per-token lexicon lookup with misaki's rules → [`OovModel`] for what no lexicon knows →
//! one phoneme string.

/// A Penn Treebank tag, as spaCy's `en_core_web_sm` gives misaki: `NN`, `NNP`, `VB`, `VBD`,
/// `VBN`, `VBP`, `VBZ`, `JJ`, `RB`, `IN`, `DT`, `PRP`, `TO`, `CD`, `.`, `,`, `$`, `HYPH`...
pub type Tag = &'static str;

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

/// The default tagger: no opinion, the pipeline's rule tags stand.
pub struct NoTagger;

impl Tagger for NoTagger {
    fn tag(&self, tokens: &[&str]) -> Vec<Option<Tag>> {
        vec![None; tokens.len()]
    }
}

/// The default model for unknown words: none, so the pipeline spells or splits them.
pub struct NoOov;

impl OovModel for NoOov {
    fn phonemes(&self, _word: &str) -> Option<String> {
        None
    }
}
