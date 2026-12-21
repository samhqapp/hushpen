//! Homographs the tagger's tag alone does not settle. Each fix rewrites the tag of one word so
//! misaki's lexicon lookup lands on the right entry: `read` keys ɹˈɛd on `VBD`/`VBN` and ɹˈid
//! on `DEFAULT` (misaki also maps `VBP` to ɹˈɛd, so a present `read` must leave as `VB`);
//! `used` before `to` is jˈust on `VBD` or `JJ`; `bass` is bˈAs on `ADJ`; `tear` and `bow` take
//! their `VERB` reading (tˈɛɹ, bˈW) for the noun senses "a rip" and "a bend or a ship's front".
//! The rest fix tagger slips on words whose noun and verb readings differ (`STRESS`), using the
//! clause shape: `the camera records in HD` and `muscles contract when` need a verb there.

use super::Tag;
use crate::g2p::OTHER_SENSE;

/// Words near `lead` that make it the metal: `lead pipes`, `toxic lead`, `lead poisoning`.
const METAL: [&str; 24] = [
    "pipe",
    "pipes",
    "paint",
    "poisoning",
    "pencil",
    "pencils",
    "toxic",
    "zinc",
    "copper",
    "tin",
    "iron",
    "metal",
    "metals",
    "mercury",
    "arsenic",
    "solder",
    "bullet",
    "bullets",
    "shot",
    "weights",
    "ore",
    "apron",
    "contamination",
    "exposure",
];
/// Words near `row` that make it an argument: `a blazing row over pay`.
const QUARREL: [&str; 14] = [
    "blazing",
    "furious",
    "heated",
    "bitter",
    "huge",
    "public",
    "diplomatic",
    "political",
    "erupted",
    "broke",
    "over",
    "about",
    "had",
    "after",
];

/// Words before a verb that make it the base form: `did you read`, `to read`, `can read`.
const BASE_BEFORE: [&str; 15] = [
    "do", "does", "did", "will", "would", "can", "could", "should", "may", "might", "must", "to",
    "'ll", "'d", "shall",
];
const HAVE: [&str; 5] = ["have", "has", "had", "'ve", "having"];
/// Words that mark the sentence as past or as present for a bare `read`.
const PAST: [&str; 9] = [
    "yesterday",
    "ago",
    "last",
    "earlier",
    "previously",
    "once",
    "already",
    "could",
    "then",
];
const PRESENT: [&str; 11] = [
    "every",
    "usually",
    "always",
    "often",
    "daily",
    "now",
    "nowadays",
    "sometimes",
    "generally",
    "tomorrow",
    "rarely",
];
/// Forms of `be` and `get` before `used to` in the sense "accustomed to".
const BE_GET: [&str; 19] = [
    "am", "is", "are", "was", "were", "be", "been", "being", "'s", "'re", "'m", "get", "gets",
    "got", "getting", "gotten", "become", "became", "becoming",
];
const FISH: [&str; 14] = [
    "fish",
    "fishing",
    "caught",
    "catch",
    "lake",
    "river",
    "sea",
    "striped",
    "largemouth",
    "smallmouth",
    "grilled",
    "fillet",
    "trout",
    "pond",
];
const CRYING: [&str; 19] = [
    "eye",
    "eyes",
    "cheek",
    "cheeks",
    "cry",
    "cried",
    "crying",
    "wept",
    "weep",
    "shed",
    "wipe",
    "wiped",
    "joy",
    "rolled",
    "streaming",
    "burst",
    "tissue",
    "face",
    "gas",
];
const RIP: [&str; 18] = [
    "wear",
    "fabric",
    "jacket",
    "shirt",
    "pants",
    "jeans",
    "sleeve",
    "paper",
    "muscle",
    "ligament",
    "hamstring",
    "acl",
    "meniscus",
    "cuff",
    "seam",
    "hole",
    "tent",
    "sheet",
];
const BOW_BEND: [&str; 20] = [
    "take",
    "took",
    "takes",
    "taking",
    "taken",
    "deep",
    "final",
    "curtain",
    "ship",
    "ships",
    "boat",
    "vessel",
    "deck",
    "hull",
    "stern",
    "waves",
    "yacht",
    "port",
    "starboard",
    "crew",
];
/// Nouns after which `minute` means "tiny": `minute changes`, `a minute amount`.
const TINY: [&str; 24] = [
    "amount",
    "amounts",
    "detail",
    "details",
    "quantity",
    "quantities",
    "difference",
    "differences",
    "change",
    "changes",
    "particle",
    "particles",
    "trace",
    "traces",
    "fraction",
    "crack",
    "cracks",
    "variation",
    "variations",
    "fragments",
    "organisms",
    "droplets",
    "hole",
    "holes",
];

/// Adverbs skipped when looking for the verb before a word: `am not used to`, `seems quite content`.
const ADVERBS: [&str; 16] = [
    "not",
    "n't",
    "never",
    "so",
    "really",
    "quite",
    "still",
    "already",
    "completely",
    "totally",
    "pretty",
    "very",
    "fairly",
    "rather",
    "perfectly",
    "too",
];
/// Verbs that link a subject to an adjective: `seems content`, `are minute`.
const LINKING: [&str; 24] = [
    "am", "is", "are", "was", "were", "be", "been", "being", "'s", "'re", "'m", "seem", "seems",
    "seemed", "feel", "feels", "felt", "look", "looks", "looked", "remain", "remains", "remained",
    "stay",
];
const TIME: [&str; 8] = [
    "day", "week", "night", "morning", "evening", "month", "year", "weekend",
];
/// Words whose noun and verb readings differ, so a wrong noun or verb tag is heard.
const STRESS: [&str; 31] = [
    "record", "present", "object", "project", "permit", "contract", "conflict", "progress",
    "suspect", "survey", "abuse", "rebel", "insult", "contest", "import", "convert", "reject",
    "decrease", "increase", "produce", "conduct", "refuse", "excuse", "house", "desert", "upset",
    "wind", "tear", "wound", "bow", "lead",
];
/// Words that end a clause when looking for its verb.
const CLAUSE_END: [&str; 20] = [
    ",", ".", "!", "?", ";", ":", "when", "while", "as", "because", "if", "until", "after",
    "before", "since", "and", "but", "or", "that", "which",
];
/// Finite verbs after which a bare verb is normal: `helps produce`, `let them object`.
const BARE_AFTER: [&str; 12] = [
    "help", "helps", "helped", "let", "lets", "make", "makes", "made", "saw", "watched", "heard",
    "had",
];
/// Nouns after which `learned` means "having much knowledge": `a learned scholar`.
const SCHOLAR: [&str; 22] = [
    "man",
    "men",
    "woman",
    "women",
    "scholar",
    "scholars",
    "professor",
    "professors",
    "judge",
    "judges",
    "friend",
    "gentleman",
    "gentlemen",
    "colleague",
    "colleagues",
    "society",
    "doctor",
    "doctors",
    "person",
    "people",
    "author",
    "treatise",
];

pub(super) fn apply(tokens: &[&str], tags: &mut [Tag]) {
    let lower: Vec<String> = tokens.iter().map(|t| t.to_lowercase()).collect();
    let word = |i: usize| lower.get(i).map_or("", String::as_str);
    let near = |i: usize, span: usize, set: &[&str]| {
        (i.saturating_sub(span)..(i + span + 1).min(lower.len()))
            .any(|j| j != i && set.contains(&word(j)))
    };
    for i in 0..tokens.len() {
        let prev = if i > 0 { word(i - 1) } else { "" };
        // The word before `i`, skipping adverbs such as `not` and `quite`.
        let before = (0..i)
            .rev()
            .map(word)
            .find(|w| !ADVERBS.contains(w))
            .unwrap_or("");
        let tag = tags[i];
        let next_tag = tags.get(i + 1).copied().unwrap_or(".");
        let base = word(i)
            .strip_suffix("es")
            .filter(|b| STRESS.contains(b))
            .or(word(i).strip_suffix('s'));
        let stress_plural = base.is_some_and(|b| STRESS.contains(&b));
        // No finite verb follows in this clause, so this word must be its verb.
        let no_verb_after = || {
            (i + 1..lower.len())
                .take_while(|&j| !CLAUSE_END.contains(&word(j)))
                .all(|j| !matches!(tags[j], "VBZ" | "VBP" | "VBD" | "MD"))
        };
        tags[i] = match word(i) {
            "read" if tag.starts_with("VB") => {
                let (from, to) = sentence(&lower, i);
                let others = (from..to).filter(|&j| j != i);
                // The nearest helper verb within three words: `to read`, `have read`.
                let helper = (i.saturating_sub(3)..i)
                    .rev()
                    .map(word)
                    .find(|w| BASE_BEFORE.contains(w) || HAVE.contains(w));
                let present = |j: usize| {
                    PRESENT.contains(&word(j))
                        || (word(j) == "each" && TIME.contains(&word(j + 1)))
                        || matches!(tags[j], "VBZ" | "VBP")
                };
                if BE_GET.contains(&before) {
                    // `was read aloud`: a passive.
                    "VBN"
                } else if let Some(helper) = helper {
                    if HAVE.contains(&helper) { "VBN" } else { "VB" }
                } else if matches!(prev, "he" | "she" | "it")
                    || matches!(tags[i.saturating_sub(1)], "NN" | "NNP") && i > 0
                {
                    // A singular subject: the present would be `reads`.
                    "VBD"
                } else if others.clone().any(present) {
                    "VB"
                } else if others
                    .clone()
                    .any(|j| PAST.contains(&word(j)) || tags[j] == "VBD")
                {
                    "VBD"
                } else if tag == "VBP" {
                    "VB"
                } else {
                    tag
                }
            }
            // `the camera records in HD`: after `the camera` the clause needs a verb.
            _ if stress_plural
                && tag == "NNS"
                && i >= 2
                && matches!(tags[i - 1], "NN" | "NNP")
                && matches!(tags[i - 2], "DT" | "PRP$")
                && matches!(
                    next_tag,
                    "IN" | "DT" | "PRP$" | "RB" | "TO" | "PRP" | "RP" | ","
                )
                && no_verb_after() =>
            {
                "VBZ"
            }
            // `muscles contract when`, `the two dates conflict.`: a plural subject, then its verb.
            w if STRESS.contains(&w)
                && tag.starts_with("NN")
                && i >= 1
                && (tags[i - 1] == "NNS" || matches!(prev, "we" | "they" | "you" | "i"))
                // `the truck collects refuse`: an `-s` word after a noun is that noun's verb.
                && !(i >= 2 && tags[i - 1] == "NNS" && matches!(tags[i - 2], "NN" | "NNP"))
                && !matches!(word(i.wrapping_sub(2)), "a" | "an" | "one" | "this" | "that" | "each" | "every")
                && matches!(next_tag, "IN" | "WRB" | "RB" | "TO" | "." | "," | "DT" | "PRP$")
                && no_verb_after() =>
            {
                "VBP"
            }
            // `collects refuse`: a verb straight after a finite verb is its object.
            w if STRESS.contains(&w)
                && tag.starts_with("VB")
                && i >= 1
                && matches!(tags[i - 1], "VBZ" | "VBD")
                && !BE_GET.contains(&prev)
                && !BARE_AFTER.contains(&prev)
                && !HAVE.contains(&prev)
                && !BASE_BEFORE.contains(&prev) =>
            {
                "NN"
            }
            // `a big upset.`: an adjective with no noun after it heads the phrase.
            "upset" | "content" | "invalid"
                if tag == "JJ"
                    && (matches!(prev, "a" | "an" | "the")
                        || tags[i.saturating_sub(1)] == "JJ"
                            && matches!(word(i.wrapping_sub(2)), "a" | "an" | "the"))
                    && !matches!(next_tag, "NN" | "NNS" | "NNP" | "JJ" | "CD") =>
            {
                "NN"
            }
            "content"
                if LINKING.contains(&before)
                    && matches!(word(i + 1), "with" | "to" | "." | "," | "!" | "?") =>
            {
                "JJ"
            }
            "learned"
                if matches!(prev, "a" | "an" | "the" | "most" | "very")
                    && SCHOLAR.contains(&word(i + 1)) =>
            {
                "JJ"
            }
            "used" if word(i + 1) == "to" => match (BE_GET.contains(&before), tags.get(i + 2)) {
                // `was used to buy food`: a passive with a purpose, jˈuzd.
                (true, Some(&"VB")) => "VBN",
                (true, _) => "JJ",
                (false, _) if tag == "VBN" => tag,
                (false, _) => "VBD",
            },
            // `Produce prices went up.`, `fresh produce stalls`: a noun before a noun. At the start
            // of a sentence only when a verb follows, so `Produce results quickly.` stays a verb.
            w if STRESS.contains(&w)
                && !matches!(w, "house" | "wind" | "tear" | "wound" | "bow" | "lead")
                && tag.starts_with("VB")
                && matches!(next_tag, "NN" | "NNS")
                && if i == 0 || matches!(prev, "." | "!" | "?" | "\"") {
                    !no_verb_after()
                } else {
                    matches!(tags[i - 1], "DT" | "JJ" | "PRP$" | "IN")
                } =>
            {
                "NN"
            }
            "lead" | "leads"
                if (!tag.starts_with("VB") && near(i, 3, &METAL))
                    || matches!(prev, "pencil" | "pencils") =>
            {
                OTHER_SENSE
            }
            // `they rowed about money`, `rowing with her`, `rowed over pay`, but not `rowed over
            // the bay`. The bare verb sense is too rare to guess, so these words must follow.
            "row" | "rows" | "rowed" | "rowing"
                if tag.starts_with("VB")
                    && match word(i + 1) {
                        "about" => true,
                        "with" => {
                            matches!(
                                word(i + 2),
                                "him" | "her" | "them" | "me" | "us" | "you" | "each"
                            )
                        }
                        "over" => {
                            !matches!(tags.get(i + 2), Some(&("DT" | "IN" | "TO" | "RB")) | None)
                        }
                        _ => false,
                    } =>
            {
                OTHER_SENSE
            }
            // Not `a row of seats`, `in a row`, `the front row`, or `row the boat`.
            "row" | "rows"
                if tag.starts_with("NN")
                    && (matches!(prev, "a" | "the") || QUARREL.contains(&prev))
                    && word(i + 1) != "of"
                    && !matches!(word(i.wrapping_sub(2)), "in" | "front" | "back")
                    && near(i, 3, &QUARREL) =>
            {
                OTHER_SENSE
            }
            "bass" if near(i, 4, &FISH) => "NN",
            "bass" => "JJ",
            "tear" | "tears" if tag.starts_with("NN") && !near(i, 5, &CRYING) => {
                let rip =
                    near(i, 4, &RIP) || (word(i) == "tear" && matches!(word(i + 1), "in" | "on"));
                match (rip, word(i)) {
                    (true, "tear") => "VB",
                    (true, _) => "VBZ",
                    _ => tag,
                }
            }
            "bow" | "bows" if tag.starts_with("NN") && near(i, 5, &BOW_BEND) => {
                if word(i) == "bow" { "VB" } else { "VBZ" }
            }
            "minute" => {
                let tiny_after = TINY.contains(&word(i + 1))
                    && !matches!(prev, "last" | "one" | "per" | "each" | "-");
                // `the differences are minute.`
                let predicate = LINKING.contains(&before)
                    && matches!(word(i + 1), "." | "," | "!" | "?" | "and");
                if tiny_after || predicate {
                    "JJ"
                } else if tag == "JJ" {
                    "NN"
                } else {
                    tag
                }
            }
            _ => tag,
        };
    }
}

/// The token range of the sentence around `i`.
fn sentence(lower: &[String], i: usize) -> (usize, usize) {
    let end = |t: &String| matches!(t.as_str(), "." | "!" | "?");
    let from = lower[..i].iter().rposition(end).map_or(0, |j| j + 1);
    let to = lower[i..]
        .iter()
        .position(end)
        .map_or(lower.len(), |j| i + j);
    (from, to)
}
