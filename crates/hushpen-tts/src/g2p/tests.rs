//! Expected values are misaki 0.9.4's own output (`tmp/g2p-eval/reference.py`, set up as
//! Kokoro's KPipeline: spaCy `en_core_web_sm`, espeak fallback).

use super::*;

fn us(text: &str) -> String {
    G2p::new(false).phonemes(text)
}

fn gb(text: &str) -> String {
    G2p::new(true).phonemes(text)
}

#[test]
fn numbers() {
    assert_eq!(
        us("There are 7 days in a week."),
        "ðˌɛɹ ɑɹ sˈɛvən dˈAz ɪn ɐ wˈik."
    );
    assert_eq!(
        us("The stadium holds 45,000 people."),
        "ðə stˈAdiəm hˈOldz fˈɔɹTi fˈIv θˈWzᵊnd pˈipᵊl."
    );
    assert_eq!(
        us("The temperature dropped to -5 degrees."),
        "ðə tˈɛmpɹəʧəɹ dɹˈɑpt tə mˈInəs fˈIv dəɡɹˈiz."
    );
    assert_eq!(
        us("Version 2.0 fixed the bug."),
        "vˈɜɹʒən tˈu fˈɪkst ðə bˈʌɡ."
    );
    assert_eq!(
        us("About 3.5 million people live there."),
        "əbˈWt θɹˈi pYnt fˈIv mˈɪljᵊn pˈipᵊl lˈɪv ðˈɛɹ."
    );
    assert_eq!(
        gb("Pages 40-45 explain the method."),
        "pˈAʤɪz fˌɔːtifˈɔːti fˈIv ɪksplˈAn ðə mˈɛθəd."
    );
    assert_eq!(
        gb("She finished 3rd out of 112 runners."),
        "ʃˌiː fˈɪnɪʃt θˈɜːd ˈWt ɒv wˈʌn hˈʌndɹəd twˈɛlv ɹˈʌnəz."
    );
}

#[test]
fn money() {
    assert_eq!(
        us("Rent went up to $1,850."),
        "ɹˈɛnt wˈɛnt ˌʌp tə wˈʌn θˈWzᵊnd ˈAt hˈʌndɹəd fˈɪfti dˈɑləɹz."
    );
    assert_eq!(
        us("Each seat costs $49.95."),
        "ˈiʧ sˈit kˈɔsts fˈɔɹTi nˈIn dˈɑləɹz ænd nˈIndi fˈIv sˈɛnts."
    );
    assert_eq!(
        us("The refund was $17."),
        "ðə ɹˈifˌʌnd wʌz sˌɛvəntˈin dˈɑləɹz."
    );
    assert_eq!(
        gb("The book is $12.99 online."),
        "ðə bˈʊk ɪz twˈɛlv dˈɒləz and nˈInti nˈIn sˈɛnts ɒnlˈIn."
    );
}

#[test]
fn dates_and_times() {
    assert_eq!(
        us("The bridge opened in 1937."),
        "ðə bɹˈɪʤ ˈOpᵊnd ɪn nˌIntˈin θˈɜɹTi sˈɛvən."
    );
    assert_eq!(
        us("The project ran from 2018 to 2021."),
        "ðə pɹˈɑʤˌɛkt ɹˈæn fɹʌm twˈɛnti ˌAtˈin tə twˈɛnti twˈɛnti wˈʌn."
    );
    assert_eq!(
        us("The festival is on August 21st."),
        "ðə fˈɛstəvᵊl ɪz ˌɔn ˈɔɡəst twˈɛnti fˈɜɹst."
    );
    assert_eq!(us("I woke up at 4:15."), "ˌI wˈOk ˌʌp æt fˈɔɹ:fˈɪftin.");
    assert_eq!(us("Dinner is at 7 o'clock."), "dˈɪnəɹ ɪz æt sˈɛvən əklˈɑk.");
    assert_eq!(
        gb("The show starts at 8 pm."),
        "ðə ʃˈQ stˈɑːts at ˈAt pˌiːˈɛm."
    );
}

#[test]
fn acronyms() {
    assert_eq!(us("The GPU runs hot."), "ðə ʤˌipˌijˈu ɹˈʌnz hˈɑt.");
    assert_eq!(us("The URL is wrong."), "ðə jˌuˌɑɹˈɛl ɪz ɹˈɔŋ.");
    assert_eq!(us("The RAM is full."), "ðə ɹˈæm ɪz fˈʊl.");
    assert_eq!(us("He lives in the US."), "hˌi lˈɪvz ɪn ðə jˌuˈɛs.");
}

#[test]
fn contractions_and_possessives() {
    assert_eq!(us("She'd like a cup of tea."), "ʃˌid lˈIk ɐ kˈʌp ʌv tˈi.");
    assert_eq!(us("What's your name?"), "wˌʌts jʊɹ nˈAm?");
    assert_eq!(us("It wouldn't open."), "ˌɪt wˈʊdᵊnt ˈOpᵊn.");
    assert_eq!(
        us("The kids' toys are everywhere."),
        "ðə kˈɪdz tˈYz ɑɹ ˈɛvɹiwˌɛɹ."
    );
    assert_eq!(us("That's the best part."), "ðˈæts ðə bˈɛst pˈɑɹt.");
    assert_eq!(gb("She hasn't replied."), "ʃˌiː hˈazᵊnt ɹɪplˈId.");
    assert_eq!(gb("That'll do."), "ðˈatᵊl dˈuː.");
}

#[test]
fn compounds() {
    assert_eq!(
        us("Use a high-quality cable."),
        "jˈuz ɐ hˌIkwˈɑləTi kˈAbᵊl."
    );
    assert_eq!(
        us("He is a forty-year-old man."),
        "hˌi ɪz ɐ fˈɔɹTijˌɪɹˈOld mˈæn."
    );
    assert_eq!(
        us("We took a short-cut home."),
        "wˌi tˈʊk ɐ ʃˈɔɹtkˌʌt hˈOm."
    );
    assert_eq!(
        us("The log-in page loads slowly."),
        "ðə lˈɔɡˌɪn pˈAʤ lˈOdz slˈOli."
    );
}

#[test]
fn endings_stress_and_punctuation() {
    assert_eq!(
        us("He opened the box carefully."),
        "hˌi ˈOpᵊnd ðə bˈɑks kˈɛɹfᵊli."
    );
    assert_eq!(
        us("The lights flickered twice."),
        "ðə lˈIts flˈɪkəɹd twˈIs."
    );
    assert_eq!(us("Yes! We did it!"), "jˈɛs! wˌi dˈɪd ɪt!");
    assert_eq!(gb("She tipped $2."), "ʃˌiː tˈɪpt tˈuː dˈɒləz.");
    assert_eq!(gb("The printer jammed."), "ðə pɹˈɪntə ʤˈamd.");
}

#[test]
fn homographs_follow_the_rule_tags() {
    assert_eq!(us("Please record the meeting."), "plˈiz ɹəkˈɔɹd ðə mˈiTɪŋ.");
    assert_eq!(us("The sow fed her piglets."), "ðə sˈW fˈɛd hɜɹ pˈɪɡləts.");
    assert_eq!(us("I object to that plan."), "ˌI əbʤˈɛkt tə ðˈæt plˈæn.");
}

#[test]
fn the_tagger_keeps_the_rule_tags_that_match_spacy() {
    // The perceptron reads `IT` as a pronoun, `-5` as `:`, `am` as a verb and `in` as `IN`.
    assert!(us("Contact the IT team.").contains("ˌItˈi"));
    assert!(us("The WHO issued a warning.").contains("dˌʌbᵊljuˌAʧˈO"));
    assert!(us("Wake me up at 6 am.").contains("ˌAˈɛm"));
    assert!(us("It was -5 outside.").contains("mˈInəs fˈIv"));
    assert!(us("Well, that settles it.").contains("ðˈæt"));
}

#[test]
fn names_whose_spelling_hides_the_sound_come_from_the_built_in_list() {
    assert!(us("Siobhan met Niamh and Saoirse.").starts_with("ʃɪvˈɔn mˈɛt nˈiv ænd sˈɜɹʃə"));
    assert!(us("Prof. Nguyen spoke.").contains("nwˈɪn"));
    assert!(gb("Chloe met Eoin.").contains("klˈQi") && gb("Chloe met Eoin.").contains("ˈQən"));
    // The lexicon's own entry wins over the list.
    assert!(us("Oisin spoke.").starts_with("ˈOʃin"));
}

#[test]
fn lead_the_metal_and_row_the_argument_have_their_own_sense() {
    let lead = |text: &str| us(text).contains("lˈɛd");
    assert!(lead("Old lead pipes are toxic."));
    assert!(lead("Lead paint is toxic."));
    assert!(!lead("She will lead the team."));
    assert!(!lead("Our team took the lead."));
    let quarrel = |text: &str| us(text).contains("ɹˈW");
    assert!(quarrel("They had a row over money."));
    assert!(quarrel("A blazing row broke out."));
    assert!(!quarrel("We sat in the front row."));
    assert!(!quarrel("They won three games in a row."));
    assert!(!quarrel("A row of houses."));
    assert!(gb("They had a row over money.").contains("ɹˈW"));
}

#[test]
fn the_second_senses_cover_plurals_and_verb_forms() {
    let quarrel = |text: &str, ps: &str| us(text).contains(ps) && gb(text).contains(ps);
    assert!(quarrel("The rows over pay went on for weeks.", "ɹˈWz"));
    assert!(quarrel("Bitter rows broke out.", "ɹˈWz"));
    assert!(quarrel("They rowed about money.", "ɹˈWd"));
    assert!(quarrel("They were rowing with her again.", "ɹˈWɪŋ"));
    assert!(us("The rows of seats were full.").contains("ɹˈOz"));
    assert!(us("They rowed over the bay.").contains("ɹˈOd"));
    assert!(us("She goes rowing on Sundays.").contains("ɹˈOɪŋ"));
    assert!(us("Pencil leads break easily.").contains("lˈɛdz"));
    assert!(us("She leads the team.").contains("lˈidz"));
}

/// Where misaki's own reading is wrong, the line follows the dictionary meaning instead.
#[test]
fn homographs_read_by_meaning() {
    let both = |text: &str, ps: &str| us(text).contains(ps) && gb(text).contains(ps);
    // The music sense is "base"; misaki reads it as the fish.
    assert!(both("The bass line is great.", "bˈAs"));
    // A ship's front and a bend are both "bough"; misaki reads them as the knot.
    assert!(both("The bow of the ship rose.", "bˈW"));
    assert!(both("Take a bow after the show.", "bˈW"));
    // The noun before a noun.
    assert!(us("Produce prices went up.").contains("pɹˈOdˌus"));
    assert!(gb("Produce prices went up.").contains("pɹˈɒdjuːs"));
    assert!(us("Produce results quickly.").contains("pɹədˈus"));
    // The verb after a plural subject; misaki reads it as the noun.
    assert!(us("Muscles contract when cold.").contains("kəntɹˈækt"));
    assert!(gb("Muscles contract when cold.").contains("kəntɹˈakt"));
}

struct Past;
impl Tagger for Past {
    fn tag(&self, tokens: &[&str]) -> Vec<Option<Tag>> {
        tokens
            .iter()
            .map(|t| (*t == "read").then_some("VBD"))
            .collect()
    }
}

struct Names;
impl OovModel for Names {
    fn phonemes(&self, word: &str) -> Option<String> {
        (word == "Patel's").then(|| "pətˈɛlz".to_owned())
    }
}

#[test]
fn hooks_override_tags_and_unknown_words() {
    let g2p = G2p::with_hooks(false, Box::new(Past), Box::new(Names));
    assert_eq!(g2p.phonemes("I read the book."), "ˌI ɹˈɛd ðə bˈʊk.");
    assert_eq!(
        g2p.phonemes("Dr. Patel's flight leaves early."),
        "dˈɑktəɹ pətˈɛlz flˈIt lˈivz ˈɜɹli."
    );
}

#[test]
fn sentences_split_for_kokoro() {
    let g2p = G2p::new(false);
    assert_eq!(
        g2p.sentences("Hi. The cat sat down. Then it slept!"),
        ["hˈI. ðə kˈæt sˈæt dˌWn.", "ðˈɛn ɪt slˈɛpt!"]
    );
    assert!(g2p.sentences(" ... ").is_empty());
    // misaki's words; `Hushpen` and `macOS` are unknown to it and come from espeak there
    // (`hˈʌʃpən`, `mˌækˌOˈɛs`) and from the last resort here.
    assert_eq!(
        g2p.sentences(
            "Hushpen 2.0 costs $45.99 on 12 March 2025 at 3:30. Dr. Smith's iPhone runs macOS \
             (GitHub's API), 50% off! The café opens on the 21st."
        ),
        [
            "hˌʌʃpˈɛn tˈu kˈɔsts fˈɔɹTi fˈIv dˈɑləɹz ænd nˈIndi nˈIn sˈɛnts ˌɔn twˈɛlv mˈɑɹʧ \
             twˈɛnti twˈɛnti fˈIv æt θɹˈi:θˈɜɹTi.",
            "dˈɑktəɹ smˈɪθs ˈIfˌOn ɹˈʌnz mˌækˌOˈɛs (ɡˌɪthˈʌbz ˌApˌiˈI), fˈɪfti pəɹsˈɛnt ˈɔf!",
            "ðə kæfˈA ˈOpᵊnz ˌɔn ðə twˈɛnti fˈɜɹst.",
        ]
    );
    assert_eq!(
        g2p.sentences("The 70th and 100th runners opened 3 boxes, waiting for €2 and £1,000,000."),
        [
            "ðə sˈɛvəntiəθ ænd wˈʌn hˈʌndɹədθ ɹˈʌnəɹz ˈOpᵊnd θɹˈi bˈɑksᵻz, wˈATɪŋ fɔɹ tˈu jˈʊɹOz \
             ænd wˈʌn mˈɪljᵊn pˈWndz."
        ]
    );
}

/// Edit distance between two phoneme strings, spaces left out.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().filter(|c| !c.is_whitespace()).collect();
    let b: Vec<char> = b.chars().filter(|c| !c.is_whitespace()).collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(x != y)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

/// 50 misaki sentences (numbers, money, dates, times, acronyms, contractions, compounds,
/// homographs): the phoneme error rate stays under 1% (it is 0% when this was written).
#[test]
fn phoneme_error_rate_against_misaki() {
    let g2p = G2p::new(false);
    let (mut errors, mut length, mut misses) = (0, 0, Vec::new());
    for line in include_str!("misaki-50.tsv").lines() {
        let [_, sentence, expected] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let ours = g2p.phonemes(sentence);
        let wrong = distance(&ours, expected);
        if wrong > 0 {
            misses.push(format!(
                "{sentence}\n  misaki: {expected}\n  ours:   {ours}"
            ));
        }
        errors += wrong;
        length += expected.chars().filter(|c| !c.is_whitespace()).count();
    }
    let per = 100.0 * errors as f64 / length as f64;
    assert!(per < 1.0, "PER {per:.2}%:\n{}", misses.join("\n"));
}
