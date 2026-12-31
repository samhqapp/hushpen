//! misaki's gold and silver lexicons and the lookup rules of its `Lexicon` class: special words,
//! acronyms, stress, and the `-s`, `-ed`, `-ing` endings of known stems.

use super::rules::numbers;
use super::{Ctx, OTHER_SENSE, Tag, Token};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

pub(crate) const PRIMARY: char = 'ˈ';
pub(crate) const SECONDARY: char = 'ˌ';
/// misaki's `VOWELS`: the phonemes a stress mark sits before.
pub(crate) const VOWELS: &str = "AIOQWYaiuæɑɒɔəɛɜɪʊʌᵻ";
pub(crate) const CONSONANTS: &str = "bdfhjklmnpstvwzðŋɡɹɾʃʒʤʧθ";
/// The phonemes before a final `t` that American English reads as a flap.
const US_TAUS: &str = "AIOWYiuæɑəɛɪɹʊʌ";
const DIPHTHONGS: &str = "AIOQWYʤʧ";
pub(crate) const SYMBOLS: [(&str, &str); 4] =
    [("%", "percent"), ("&", "and"), ("+", "plus"), ("@", "at")];
const ADD_SYMBOLS: [(&str, &str); 2] = [(".", "dot"), ("/", "slash")];
pub(crate) const CURRENCIES: [(char, &str, &str); 3] = [
    ('$', "dollar", "cent"),
    ('£', "pound", "pence"),
    ('€', "euro", "cent"),
];

static US: OnceLock<Lexicon> = OnceLock::new();
static GB: OnceLock<Lexicon> = OnceLock::new();

type Reading = (Box<str>, Option<Box<str>>);

/// One lexicon entry: phonemes, or phonemes by tag (`DEFAULT`, `VERB`, `NOUN`, `VBD`...), where
/// a missing value means "spell it".
enum Entry {
    One(Box<str>),
    // Most words have a single reading. Keep the larger table out of their slots.
    Tagged(Box<[Reading]>),
}

// By hand: serde's `untagged` buffers every value first and makes the load about 4 times slower.
impl<'de> Deserialize<'de> for Entry {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Visit;
        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = Entry;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("phonemes or phonemes by tag")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Entry, E> {
                Ok(Entry::One(v.into()))
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> Result<Entry, M::Error> {
                let mut tagged = Vec::new();
                while let Some((tag, ps)) = map.next_entry()? {
                    tagged.push((tag, ps));
                }
                Ok(Entry::Tagged(tagged.into_boxed_slice()))
            }
        }
        de.deserialize_any(Visit)
    }
}

/// misaki's dictionary after `grow_dictionary`: a lowercase key also answers for its capitalized
/// form and the other way round, unless the dictionary has that form itself.
struct Dict(HashMap<Box<str>, Entry>);

impl Dict {
    fn read(gz: &[u8]) -> Self {
        let mut json = Vec::new();
        flate2::read::GzDecoder::new(gz)
            .read_to_end(&mut json)
            .expect("the bundled lexicon unpacks");
        Self(serde_json::from_slice(&json).expect("the bundled lexicon parses"))
    }

    fn get(&self, word: &str) -> Option<&Entry> {
        if let Some(entry) = self.0.get(word) {
            return Some(entry);
        }
        if word.chars().count() < 2 {
            return None;
        }
        let lower = word.to_lowercase();
        if word == lower {
            let capital = capitalize(word);
            return (capital != word)
                .then(|| self.0.get(capital.as_str()))
                .flatten();
        }
        (word == capitalize(&lower))
            .then(|| self.0.get(lower.as_str()))
            .flatten()
    }

    fn contains(&self, word: &str) -> bool {
        self.get(word).is_some()
    }
}

/// Python's `str.capitalize`: the first letter upper case, the rest lower case.
fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    })
}

pub(crate) fn is_lower(word: &str) -> bool {
    word.to_lowercase() == word
}

pub(crate) fn is_upper(word: &str) -> bool {
    word.to_uppercase() == word
}

pub(crate) struct Lexicon {
    british: bool,
    golds: Dict,
    silvers: Dict,
}

/// The second reading of words misaki reads only one way, keyed on [`OTHER_SENSE`]: `lead` the
/// metal and `row` the argument, with their inflected forms. Both alphabets write them the same.
const SECOND_SENSES: [(&str, &str); 6] = [
    ("lead", "lˈɛd"),
    ("leads", "lˈɛdz"),
    ("row", "ɹˈW"),
    ("rows", "ɹˈWz"),
    ("rowed", "ɹˈWd"),
    ("rowing", "ɹˈWɪŋ"),
];

/// Common names whose spelling hides the sound, which misaki's lexicons lack and the unknown-word
/// model reads by the letters (`Siobhan` as sˈIəbhæn): name, American, British. The lexicon's
/// own entry wins where it has one.
const NAMES: [(&str, &str, &str); 44] = [
    ("Siobhan", "ʃɪvˈɔn", "ʃɪvˈɔːn"),
    ("Saoirse", "sˈɜɹʃə", "sˈɜːʃə"),
    ("Niamh", "nˈiv", "nˈiːv"),
    ("Aoife", "ˈifə", "ˈiːfə"),
    ("Caoimhe", "kˈivə", "kˈiːvə"),
    ("Aoibheann", "ˈivən", "ˈiːvən"),
    ("Sinead", "ʃɪnˈAd", "ʃɪnˈAd"),
    ("Eoin", "ˈOən", "ˈQən"),
    ("Tadhg", "tˈIɡ", "tˈIɡ"),
    ("Roisin", "ɹOʃˈin", "ɹQʃˈiːn"),
    ("Ciaran", "kˈɪɹən", "kˈɪəɹən"),
    ("Grainne", "ɡɹˈɔnjə", "ɡɹˈɔːnjə"),
    ("Padraig", "pˈɔɹɪɡ", "pˈɔːɹɪɡ"),
    ("Cillian", "kˈɪliən", "kˈɪliən"),
    ("Seamus", "ʃˈAməs", "ʃˈAməs"),
    ("Sean", "ʃˈɔn", "ʃˈɔːn"),
    ("Dafydd", "dˈævɪð", "dˈavɪð"),
    ("Sian", "ʃˈɑn", "ʃˈɑːn"),
    ("Ioan", "jˈOən", "jˈQən"),
    ("Nguyen", "nwˈɪn", "nwˈɪn"),
    ("Joaquin", "wɑkˈin", "wakˈiːn"),
    ("Jose", "hOzˈA", "hQzˈA"),
    ("Joao", "ʒuˈW", "ʒuˈW"),
    ("Garcia", "ɡɑɹsˈiə", "ɡɑːsˈiːə"),
    ("Mateo", "mətˈAO", "mətˈAQ"),
    ("Thiago", "ʧiˈɑɡO", "ʧiˈɑːɡQ"),
    ("Chloe", "klˈOi", "klˈQi"),
    ("Zoe", "zˈOi", "zˈQi"),
    ("Hermione", "həɹmˈIəni", "hɜːmˈIəni"),
    ("Phoebe", "fˈibi", "fˈiːbi"),
    ("Katherine", "kˈæθɹɪn", "kˈaθɹɪn"),
    ("Leopold", "lˈiəpˌOld", "lˈiːəpˌQld"),
    ("Jacques", "ʒˈɑk", "ʒˈak"),
    ("Pierre", "piˈɛɹ", "piˈɛː"),
    ("Francois", "fɹɑnswˈɑ", "fɹɒnswˈɑː"),
    ("Benoit", "bənwˈɑ", "bənwˈɑː"),
    ("Mohammed", "mOhˈæməd", "mQhˈaməd"),
    ("Siddharth", "sɪdˈɑɹθ", "sɪdˈɑːθ"),
    ("Patel", "pətˈɛl", "pətˈɛl"),
    ("Xi", "ʃˈi", "ʃˈiː"),
    ("Xiaoming", "ʃjˌWmˈɪŋ", "ʃjˌWmˈɪŋ"),
    ("Zhou", "ʤˈO", "ʤˈQ"),
    ("Zhang", "ʤˈɑŋ", "ʤˈaŋ"),
    ("Qian", "ʧjˈɛn", "ʧjˈɛn"),
];

impl Lexicon {
    /// The lexicon of an accent, unpacked on first use (about 6 MB of JSON each).
    pub(crate) fn get(british: bool) -> &'static Self {
        if british {
            GB.get_or_init(|| Self::read(true))
        } else {
            US.get_or_init(|| Self::read(false))
        }
    }

    fn read(british: bool) -> Self {
        let (gold, silver): (&[u8], &[u8]) = if british {
            (
                include_bytes!("../../data/gb_gold.json.gz"),
                include_bytes!("../../data/gb_silver.json.gz"),
            )
        } else {
            (
                include_bytes!("../../data/us_gold.json.gz"),
                include_bytes!("../../data/us_silver.json.gz"),
            )
        };
        let mut golds = Dict::read(gold);
        let mut silvers = Dict::read(silver);
        // misaki has one plain reading for these; the tagger's senses pick the other.
        // `rows` and `rowed` live in silver, so both dictionaries get the patch.
        for (word, other) in SECOND_SENSES {
            for dict in [&mut golds, &mut silvers] {
                if let Some(Entry::One(ps)) = dict.0.remove(word) {
                    let senses = [("DEFAULT", ps), (OTHER_SENSE, other.into())];
                    let map = senses.map(|(tag, ps)| (tag.into(), Some(ps)));
                    dict.0.insert(word.into(), Entry::Tagged(Box::new(map)));
                }
            }
        }
        for (name, us, gb) in NAMES {
            if golds.get(name).is_none() {
                let ps = if british { gb } else { us };
                golds.0.insert(name.into(), Entry::One(ps.into()));
            }
        }
        Self {
            british,
            golds,
            silvers,
        }
    }

    /// A gold entry's phonemes, its `DEFAULT` for a tagged one.
    fn gold(&self, word: &str) -> String {
        match self.golds.get(word) {
            Some(Entry::One(ps)) => ps.to_string(),
            Some(Entry::Tagged(map)) => entry_for(map, "DEFAULT").unwrap_or_default(),
            None => String::new(),
        }
    }

    /// misaki `get_NNP`: the names of the letters, the last one stressed.
    pub(crate) fn letters(&self, word: &str) -> Option<String> {
        let mut ps = String::new();
        for c in word.chars().filter(|c| c.is_alphabetic()) {
            let upper: String = c.to_uppercase().collect();
            match self.golds.get(&upper)? {
                Entry::One(p) => ps.push_str(p),
                Entry::Tagged(map) => ps.push_str(&entry_for(map, "DEFAULT")?),
            }
        }
        let ps = apply_stress(&ps, Some(0.0));
        Some(match ps.rfind(SECONDARY) {
            Some(at) => format!("{}{PRIMARY}{}", &ps[..at], &ps[at + SECONDARY.len_utf8()..]),
            None => ps,
        })
    }

    pub(crate) fn lookup(
        &self,
        word: &str,
        tag: Tag,
        stress: Option<f32>,
        ctx: Option<&Ctx>,
    ) -> Option<String> {
        let mut word = word.to_owned();
        let mut is_nnp = false;
        if is_upper(&word) && !self.golds.contains(&word) {
            word = word.to_lowercase();
            is_nnp = tag == "NNP";
        }
        let mut entry = self.golds.get(&word);
        if entry.is_none() && !is_nnp {
            entry = self.silvers.get(&word);
        }
        let ps = match entry {
            None => None,
            Some(Entry::One(ps)) => Some(ps.to_string()),
            Some(Entry::Tagged(map)) => {
                let key = if ctx.is_some_and(|ctx| ctx.future_vowel.is_none())
                    && reading(map, "None").is_some()
                {
                    "None"
                } else if reading(map, tag).is_some() {
                    tag
                } else {
                    parent_tag(tag)
                };
                match reading(map, key) {
                    Some(value) => value.as_deref().map(str::to_owned),
                    None => entry_for(map, "DEFAULT"),
                }
            }
        };
        match ps {
            Some(ps) if is_nnp && !ps.contains(PRIMARY) => self
                .letters(&word)
                .or_else(|| Some(apply_stress(&ps, stress))),
            Some(ps) => Some(apply_stress(&ps, stress)),
            None => self.letters(&word),
        }
    }

    /// Whether either lexicon has `word` as it is spelled.
    pub(crate) fn has_word(&self, word: &str) -> bool {
        self.golds.contains(word) || self.silvers.contains(word)
    }

    pub(crate) fn is_known(&self, word: &str) -> bool {
        if self.golds.contains(word)
            || SYMBOLS.iter().any(|(s, _)| *s == word)
            || self.silvers.contains(word)
        {
            return true;
        }
        if word.is_empty()
            || !word
                .chars()
                .all(|c| c.is_alphabetic() && is_lexicon_char(c))
        {
            return false;
        }
        if word.chars().count() == 1 {
            return true;
        }
        if is_upper(word) && self.golds.contains(&word.to_lowercase()) {
            return true;
        }
        let rest = &word[word.chars().next().map_or(0, char::len_utf8)..];
        is_upper(rest)
    }

    fn special_case(&self, word: &str, tag: Tag, stress: Option<f32>, ctx: &Ctx) -> Option<String> {
        if tag == "ADD"
            && let Some((_, name)) = ADD_SYMBOLS.iter().find(|(s, _)| *s == word)
        {
            return self.lookup(name, "", Some(-0.5), Some(ctx));
        }
        if let Some((_, name)) = SYMBOLS.iter().find(|(s, _)| *s == word) {
            return self.lookup(name, "", None, Some(ctx));
        }
        let inner = word.trim_matches('.');
        if inner.contains('.')
            && !word.replace('.', "").is_empty()
            && word.chars().all(|c| c == '.' || c.is_alphabetic())
            && word
                .split('.')
                .map(|p| p.chars().count())
                .max()
                .unwrap_or(0)
                < 3
        {
            return self.letters(word);
        }
        match word {
            "a" | "A" => return Some(if tag == "DT" { "ɐ" } else { "ˈA" }.to_owned()),
            "am" | "Am" | "AM" => {
                if tag.starts_with("NN") {
                    return self.letters(word);
                }
                if ctx.future_vowel.is_none() || word != "am" || stress.is_some_and(|s| s > 0.0) {
                    return Some(self.gold("am"));
                }
                return Some("ɐm".to_owned());
            }
            "an" | "An" | "AN" => {
                if word == "AN" && tag.starts_with("NN") {
                    return self.letters(word);
                }
                return Some("ɐn".to_owned());
            }
            "I" if tag == "PRP" => return Some(format!("{SECONDARY}I")),
            "by" | "By" | "BY" if parent_tag(tag) == "ADV" => return Some("bˈI".to_owned()),
            "to" | "To" => return Some(self.to(ctx)),
            "TO" if matches!(tag, "TO" | "IN") => return Some(self.to(ctx)),
            "in" | "In" => return Some(in_(tag, ctx)),
            "IN" if tag != "NNP" => return Some(in_(tag, ctx)),
            "the" | "The" => return Some(the(ctx)),
            "THE" if tag == "DT" => return Some(the(ctx)),
            _ => {}
        }
        if tag == "IN" && matches!(word.to_lowercase().as_str(), "vs" | "vs.") {
            return self.lookup("versus", "", None, Some(ctx));
        }
        if matches!(word, "used" | "Used" | "USED") {
            let Some(Entry::Tagged(map)) = self.golds.get("used") else {
                return None;
            };
            let key = if matches!(tag, "VBD" | "JJ") && ctx.future_to {
                "VBD"
            } else {
                "DEFAULT"
            };
            return entry_for(map, key);
        }
        None
    }

    fn to(&self, ctx: &Ctx) -> String {
        match ctx.future_vowel {
            None => self.gold("to"),
            Some(false) => "tə".to_owned(),
            Some(true) => "tʊ".to_owned(),
        }
    }

    pub(crate) fn s_ending(&self, stem: Option<String>) -> Option<String> {
        let stem = stem.filter(|s| !s.is_empty())?;
        let last = stem.chars().last()?;
        Some(if "ptkfθ".contains(last) {
            format!("{stem}s")
        } else if "szʃʒʧʤ".contains(last) {
            format!("{stem}{}z", if self.british { 'ɪ' } else { 'ᵻ' })
        } else {
            format!("{stem}z")
        })
    }

    pub(crate) fn ed_ending(&self, stem: Option<String>) -> Option<String> {
        let stem = stem.filter(|s| !s.is_empty())?;
        let mut rev = stem.chars().rev();
        let (last, before) = (rev.next()?, rev.next());
        Some(if "pkfθʃsʧ".contains(last) {
            format!("{stem}t")
        } else if last == 'd' {
            format!("{stem}{}d", if self.british { 'ɪ' } else { 'ᵻ' })
        } else if last != 't' {
            format!("{stem}d")
        } else if self.british || before.is_none() {
            format!("{stem}ɪd")
        } else if before.is_some_and(|b| US_TAUS.contains(b)) {
            format!("{}ɾᵻd", but_last(&stem))
        } else {
            format!("{stem}ᵻd")
        })
    }

    pub(crate) fn ing_ending(&self, stem: Option<String>) -> Option<String> {
        let stem = stem.filter(|s| !s.is_empty())?;
        let mut rev = stem.chars().rev();
        let (last, before) = (rev.next()?, rev.next());
        if self.british {
            if "əː".contains(last) {
                return None;
            }
        } else if last == 't' && before.is_some_and(|b| US_TAUS.contains(b)) {
            return Some(format!("{}ɾɪŋ", but_last(&stem)));
        }
        Some(format!("{stem}ɪŋ"))
    }

    pub(crate) fn stem_s(
        &self,
        word: &str,
        tag: Tag,
        stress: Option<f32>,
        ctx: Option<&Ctx>,
    ) -> Option<String> {
        let count = word.chars().count();
        if count < 3 || !word.ends_with('s') {
            return None;
        }
        let stem = if !word.ends_with("ss") && self.is_known(&word[..word.len() - 1]) {
            word[..word.len() - 1].to_owned()
        } else if (word.ends_with("'s")
            || (count > 4 && word.ends_with("es") && !word.ends_with("ies")))
            && self.is_known(&word[..word.len() - 2])
        {
            word[..word.len() - 2].to_owned()
        } else if count > 4
            && word.ends_with("ies")
            && self.is_known(&format!("{}y", &word[..word.len() - 3]))
        {
            format!("{}y", &word[..word.len() - 3])
        } else {
            return None;
        };
        self.s_ending(self.lookup(&stem, tag, stress, ctx))
    }

    fn stem_ed(
        &self,
        word: &str,
        tag: Tag,
        stress: Option<f32>,
        ctx: Option<&Ctx>,
    ) -> Option<String> {
        let count = word.chars().count();
        if count < 4 || !word.ends_with('d') {
            return None;
        }
        let stem = if !word.ends_with("dd") && self.is_known(&word[..word.len() - 1]) {
            &word[..word.len() - 1]
        } else if count > 4
            && word.ends_with("ed")
            && !word.ends_with("eed")
            && self.is_known(&word[..word.len() - 2])
        {
            &word[..word.len() - 2]
        } else {
            return None;
        };
        self.ed_ending(self.lookup(stem, tag, stress, ctx))
    }

    fn stem_ing(
        &self,
        word: &str,
        tag: Tag,
        stress: Option<f32>,
        ctx: Option<&Ctx>,
    ) -> Option<String> {
        let count = word.chars().count();
        if count < 5 || !word.ends_with("ing") {
            return None;
        }
        let base = &word[..word.len() - 3];
        let stem = if count > 5 && self.is_known(base) {
            base.to_owned()
        } else if self.is_known(&format!("{base}e")) {
            format!("{base}e")
        } else if count > 5 && doubled_ing(word) && self.is_known(&word[..word.len() - 4]) {
            word[..word.len() - 4].to_owned()
        } else {
            return None;
        };
        self.ing_ending(self.lookup(&stem, tag, stress, ctx))
    }

    fn word(&self, word: &str, tag: Tag, stress: Option<f32>, ctx: &Ctx) -> Option<String> {
        if let Some(ps) = self.special_case(word, tag, stress, ctx) {
            return Some(ps);
        }
        let lower = word.to_lowercase();
        let mut word = word.to_owned();
        if word.chars().count() > 1
            && word.chars().filter(|&c| c != '\'').all(char::is_alphabetic)
            && word.chars().any(|c| c != '\'')
            && word != lower
            && (tag != "NNP" || word.chars().count() > 7)
            && !self.golds.contains(&word)
            && !self.silvers.contains(&word)
            && (is_upper(&word) || is_lower(&word[word.chars().next().map_or(0, char::len_utf8)..]))
            && (self.golds.contains(&lower)
                || self.silvers.contains(&lower)
                || self.stem_s(&lower, tag, stress, Some(ctx)).is_some()
                || self.stem_ed(&lower, tag, stress, Some(ctx)).is_some()
                || self.stem_ing(&lower, tag, stress, Some(ctx)).is_some())
        {
            word = lower;
        }
        if self.is_known(&word) {
            return self.lookup(&word, tag, stress, Some(ctx));
        }
        if let Some(stem) = word.strip_suffix("s'")
            && self.is_known(&format!("{stem}'s"))
        {
            return self.lookup(&format!("{stem}'s"), tag, stress, Some(ctx));
        }
        if let Some(stem) = word.strip_suffix('\'')
            && self.is_known(stem)
        {
            return self.lookup(stem, tag, stress, Some(ctx));
        }
        self.stem_s(&word, tag, stress, Some(ctx))
            .or_else(|| self.stem_ed(&word, tag, stress, Some(ctx)))
            .or_else(|| self.stem_ing(&word, tag, Some(stress.unwrap_or(0.5)), Some(ctx)))
    }

    fn append_currency(&self, ps: String, currency: Option<char>) -> String {
        let Some((_, unit, _)) = currency.and_then(|c| CURRENCIES.iter().find(|(s, ..)| *s == c))
        else {
            return ps;
        };
        match self.stem_s(&format!("{unit}s"), "", None, None) {
            Some(units) => format!("{ps} {units}"),
            None => ps,
        }
    }

    /// misaki `Lexicon.__call__`: the phonemes of one token, or `None` when no rule knows it.
    pub(crate) fn token(&self, token: &Token, ctx: &Ctx) -> Option<String> {
        let word = token
            .alias
            .unwrap_or(token.text.as_str())
            .replace(['‘', '’'], "'");
        let stress = if is_lower(&word) {
            None
        } else if is_upper(&word) {
            Some(2.0)
        } else {
            Some(0.5)
        };
        if let Some(ps) = self.word(&word, token.tag, stress, ctx) {
            return Some(self.append_currency(ps, token.currency));
        }
        if numbers::is_number(&word, token.is_head) {
            return numbers::get_number(self, &word, token.currency, token.is_head);
        }
        None
    }
}

// A few tags per word. As with a map insertion, the last value wins.
fn reading<'a>(entries: &'a [Reading], key: &str) -> Option<&'a Option<Box<str>>> {
    entries
        .iter()
        .rfind(|(tag, _)| tag.as_ref() == key)
        .map(|(_, v)| v)
}

fn entry_for(entries: &[Reading], key: &str) -> Option<String> {
    reading(entries, key).and_then(|v| v.as_deref().map(str::to_owned))
}

fn in_(tag: Tag, ctx: &Ctx) -> String {
    let stressed = ctx.future_vowel.is_none() || tag != "IN";
    format!("{}ɪn", if stressed { "ˈ" } else { "" })
}

fn the(ctx: &Ctx) -> String {
    if ctx.future_vowel == Some(true) {
        "ði"
    } else {
        "ðə"
    }
    .to_owned()
}

/// `([bcdgklmnprstvxz])\1ing$|cking$`
fn doubled_ing(word: &str) -> bool {
    let Some(stem) = word.strip_suffix("ing") else {
        return false;
    };
    let mut rev = stem.chars().rev();
    match (rev.next(), rev.next()) {
        (Some('k'), Some('c')) => true,
        (Some(a), Some(b)) => a == b && "bcdgklmnprstvxz".contains(a),
        _ => false,
    }
}

/// `A`-`Z`, `a`-`z`, the apostrophe, and the hyphen: misaki's `LEXICON_ORDS`.
pub(crate) fn is_lexicon_char(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '\'' || c == '-'
}

pub(crate) fn parent_tag(tag: Tag) -> Tag {
    if tag.starts_with("VB") {
        "VERB"
    } else if tag.starts_with("NN") {
        "NOUN"
    } else if tag.starts_with("ADV") || tag.starts_with("RB") {
        "ADV"
    } else if tag.starts_with("ADJ") || tag.starts_with("JJ") {
        "ADJ"
    } else {
        tag
    }
}

fn but_last(s: &str) -> &str {
    let mut chars = s.chars();
    chars.next_back();
    chars.as_str()
}

/// misaki's stress weight: a diphthong counts twice.
pub(crate) fn stress_weight(ps: &str) -> usize {
    ps.chars()
        .map(|c| if DIPHTHONGS.contains(c) { 2 } else { 1 })
        .sum()
}

/// misaki `apply_stress`: `-2` drops stress, `-1` (or `0` and `-0.5` on a stressed word) lowers
/// it, `0.5` to `1` adds a secondary stress to an unstressed word, `2` a primary one.
pub(crate) fn apply_stress(ps: &str, stress: Option<f32>) -> String {
    let Some(stress) = stress else {
        return ps.to_owned();
    };
    let primary = ps.contains(PRIMARY);
    let any = primary || ps.contains(SECONDARY);
    let vowels = ps.chars().any(|c| VOWELS.contains(c));
    if stress < -1.0 {
        ps.replace([PRIMARY, SECONDARY], "")
    } else if stress == -1.0 || ((stress == 0.0 || stress == -0.5) && primary) {
        ps.replace(SECONDARY, "").replace(PRIMARY, "ˌ")
    } else if [0.0, 0.5, 1.0].contains(&stress) && !any {
        if vowels {
            restress(&format!("{SECONDARY}{ps}"))
        } else {
            ps.to_owned()
        }
    } else if stress >= 1.0 && !primary && any {
        ps.replace(SECONDARY, "ˈ")
    } else if stress > 1.0 && !any {
        if vowels {
            restress(&format!("{PRIMARY}{ps}"))
        } else {
            ps.to_owned()
        }
    } else {
        ps.to_owned()
    }
}

/// Moves each stress mark to just before the next vowel.
fn restress(ps: &str) -> String {
    let chars: Vec<char> = ps.chars().collect();
    let mut keyed: Vec<(usize, char)> = chars
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let key = if c == PRIMARY || c == SECONDARY {
                chars[i..]
                    .iter()
                    .position(|v| VOWELS.contains(*v))
                    .map_or(2 * i, |j| 2 * (i + j) - 1)
            } else {
                2 * i
            };
            (key, c)
        })
        .collect();
    keyed.sort_by_key(|&(key, _)| key);
    keyed.into_iter().map(|(_, c)| c).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_reading_does_not_reserve_space_for_a_tag_table() {
        assert!(size_of::<Entry>() <= 3 * size_of::<usize>());
        let entry: Entry = serde_json::from_str(r#"{"DEFAULT":"one","VERB":null}"#).unwrap();
        let Entry::Tagged(map) = entry else {
            panic!("the tagged readings were lost");
        };
        assert_eq!(entry_for(&map, "DEFAULT").as_deref(), Some("one"));
        assert_eq!(reading(&map, "VERB"), Some(&None));
        assert_eq!(reading(&map, "NOUN"), None);
    }

    #[test]
    fn stress_rules_match_misaki() {
        assert_eq!(apply_stress("hɛlO", Some(0.5)), "hˌɛlO");
        assert_eq!(apply_stress("ˈɪt", Some(-2.0)), "ɪt");
        assert_eq!(apply_stress("pˈYnt", Some(-1.0)), "pˌYnt");
        assert_eq!(apply_stress("ɪt", Some(2.0)), "ˈɪt");
        assert_eq!(apply_stress("nˌæsə", Some(2.0)), "nˈæsə");
        assert_eq!(apply_stress("ʃʃ", Some(2.0)), "ʃʃ");
    }

    #[test]
    fn grown_dictionary_answers_both_cases() {
        let lexicon = Lexicon::get(false);
        assert!(lexicon.golds.contains("Doctor") && !lexicon.golds.0.contains_key("Doctor"));
        assert!(lexicon.golds.contains("Dr."));
        assert_eq!(lexicon.letters("FBI").as_deref(), Some("ˌɛfbˌiˈI"));
        assert_eq!(lexicon.letters("e.g.").as_deref(), Some("ˌiʤˈi"));
    }
}
