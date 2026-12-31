//! The languages whisper can decode, the `dictation.language` setting value that picks one, and
//! the check that a text is English.

use std::collections::HashSet;
use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;

use crate::cleanup::rules::FILLERS;

/// The setting value that asks the engine to detect the language.
pub const AUTO: &str = "auto";

const AUTO_WITH_PREFERENCES: &str = "auto:";

/// Packs comma-separated preferred codes into the internal dictation language value.
pub fn auto_with_preferences(codes: &str) -> String {
    format!("{AUTO_WITH_PREFERENCES}{codes}")
}

/// Returns the preferred codes for an Auto request that carries them.
pub fn auto_preferences(value: &str) -> Option<&str> {
    value.strip_prefix(AUTO_WITH_PREFERENCES)
}

/// Every language whisper knows: code and English name, in whisper's own order. The engine
/// crate checks this list against the linked whisper build.
pub const LANGUAGES: [(&str, &str); 100] = [
    ("en", "English"),
    ("zh", "Chinese"),
    ("de", "German"),
    ("es", "Spanish"),
    ("ru", "Russian"),
    ("ko", "Korean"),
    ("fr", "French"),
    ("ja", "Japanese"),
    ("pt", "Portuguese"),
    ("tr", "Turkish"),
    ("pl", "Polish"),
    ("ca", "Catalan"),
    ("nl", "Dutch"),
    ("ar", "Arabic"),
    ("sv", "Swedish"),
    ("it", "Italian"),
    ("id", "Indonesian"),
    ("hi", "Hindi"),
    ("fi", "Finnish"),
    ("vi", "Vietnamese"),
    ("he", "Hebrew"),
    ("uk", "Ukrainian"),
    ("el", "Greek"),
    ("ms", "Malay"),
    ("cs", "Czech"),
    ("ro", "Romanian"),
    ("da", "Danish"),
    ("hu", "Hungarian"),
    ("ta", "Tamil"),
    ("no", "Norwegian"),
    ("th", "Thai"),
    ("ur", "Urdu"),
    ("hr", "Croatian"),
    ("bg", "Bulgarian"),
    ("lt", "Lithuanian"),
    ("la", "Latin"),
    ("mi", "Maori"),
    ("ml", "Malayalam"),
    ("cy", "Welsh"),
    ("sk", "Slovak"),
    ("te", "Telugu"),
    ("fa", "Persian"),
    ("lv", "Latvian"),
    ("bn", "Bengali"),
    ("sr", "Serbian"),
    ("az", "Azerbaijani"),
    ("sl", "Slovenian"),
    ("kn", "Kannada"),
    ("et", "Estonian"),
    ("mk", "Macedonian"),
    ("br", "Breton"),
    ("eu", "Basque"),
    ("is", "Icelandic"),
    ("hy", "Armenian"),
    ("ne", "Nepali"),
    ("mn", "Mongolian"),
    ("bs", "Bosnian"),
    ("kk", "Kazakh"),
    ("sq", "Albanian"),
    ("sw", "Swahili"),
    ("gl", "Galician"),
    ("mr", "Marathi"),
    ("pa", "Punjabi"),
    ("si", "Sinhala"),
    ("km", "Khmer"),
    ("sn", "Shona"),
    ("yo", "Yoruba"),
    ("so", "Somali"),
    ("af", "Afrikaans"),
    ("oc", "Occitan"),
    ("ka", "Georgian"),
    ("be", "Belarusian"),
    ("tg", "Tajik"),
    ("sd", "Sindhi"),
    ("gu", "Gujarati"),
    ("am", "Amharic"),
    ("yi", "Yiddish"),
    ("lo", "Lao"),
    ("uz", "Uzbek"),
    ("fo", "Faroese"),
    ("ht", "Haitian Creole"),
    ("ps", "Pashto"),
    ("tk", "Turkmen"),
    ("nn", "Nynorsk"),
    ("mt", "Maltese"),
    ("sa", "Sanskrit"),
    ("lb", "Luxembourgish"),
    ("my", "Myanmar"),
    ("bo", "Tibetan"),
    ("tl", "Tagalog"),
    ("mg", "Malagasy"),
    ("as", "Assamese"),
    ("tt", "Tatar"),
    ("haw", "Hawaiian"),
    ("ln", "Lingala"),
    ("ha", "Hausa"),
    ("ba", "Bashkir"),
    ("jw", "Javanese"),
    ("su", "Sundanese"),
    ("yue", "Cantonese"),
];

/// The English name of a language code, or `None` for `auto` and unknown codes.
pub fn name(code: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, name)| *name)
}

/// The code of a system language tag, such as `en` for `en-IN` and `no` for `nb_NO`, or `None` for
/// a language that is not in [`LANGUAGES`].
pub fn from_tag(tag: &str) -> Option<&'static str> {
    let code = tag.split(['-', '_']).next()?.to_ascii_lowercase();
    let code = match code.as_str() {
        "nb" => "no",
        "fil" => "tl",
        "jv" => "jw",
        // The old codes that Java still gives.
        "iw" => "he",
        "in" => "id",
        code => code,
    };
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(known, _)| *known)
}

/// True for `auto` and for every code in [`LANGUAGES`]. Anything else is not a valid
/// `dictation.language`.
pub fn is_setting_value(value: &str) -> bool {
    value == AUTO || name(value).is_some()
}

/// The label for a setting value: `Auto` or the language name.
pub fn label(code: &str) -> &'static str {
    if code == AUTO {
        "Auto"
    } else {
        name(code).unwrap_or("Auto")
    }
}

/// The codes in the order a picker shows them after Auto: the recent ones first (known codes
/// only, no repeats), then English, then every other language by name.
pub fn picker_order(recent: &[String]) -> Vec<&'static str> {
    let mut order: Vec<&'static str> = Vec::with_capacity(LANGUAGES.len());
    for code in recent {
        if let Some((known, _)) = LANGUAGES.iter().find(|(known, _)| known == code)
            && !order.contains(known)
        {
            order.push(known);
        }
    }
    let mut rest: Vec<&(&str, &str)> = LANGUAGES
        .iter()
        .filter(|(code, _)| !order.contains(code))
        .collect();
    rest.sort_by_key(|(code, name)| (*code != "en", *name));
    order.extend(rest.into_iter().map(|(code, _)| *code));
    order
}

/// The recent list after choosing `code`: it goes first, repeats leave, at most five stay.
pub fn push_recent(recent: &[String], code: &str) -> Vec<String> {
    if code == AUTO {
        return recent.to_vec();
    }
    let mut next = vec![code.to_owned()];
    next.extend(recent.iter().filter(|old| *old != code).cloned());
    next.truncate(5);
    next
}

/// Common English words (SCOWL) that no spelling dictionary of another language in Latin letters
/// has, and the other common ones. `scripts/english_words.sh` writes both lists.
static ONLY_ENGLISH: LazyLock<HashSet<&str>> =
    LazyLock::new(|| include_str!("language/english_only.txt").lines().collect());
static SHARED_ENGLISH: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    include_str!("language/english_shared.txt")
        .lines()
        .collect()
});

/// Words of English grammar that other languages do not write. One of them is proof.
const GRAMMAR: &str = "the you your yours yourself with what that this these those they them their \
    theirs themselves there would could should might which who whose why how where when \
    whoever whatever whenever wherever does did doing done isn't aren't wasn't weren't don't \
    doesn't didn't can't couldn't won't wouldn't shouldn't haven't hasn't hadn't mustn't needn't \
    ain't i'm i've i'll i'd you're you've you'll you'd we're we've we'll we'd they're they've \
    they'll they'd he's he'll he'd she's she'll she'd it's it'll that's there's here's what's who's \
    where's how's let's here our ours ourselves she his him himself herself itself myself because \
    through without within until unless although though between against during toward towards \
    behind beyond around another each every both such than some something anything everything \
    nothing anyone someone everyone nobody anybody somebody everybody anymore anyway always never \
    already really very again before after yesterday tomorrow tonight please thank thanks";

/// Words of English grammar that a few other languages write too. Two different ones are proof.
const WEAK_GRAMMAR: &str = "am an and are as at be by can for had have he i if in is it must my of \
    on or so to was we were will";

/// Abbreviations that SCOWL keeps apart. Other languages write them too, so they prove nothing.
const ABBREVIATIONS: &str = "cm dr etc gb kg km mb mm mr mrs ms pm tv url vs";

/// The endings after an apostrophe, as in "Ana's" and "we're".
const CLITICS: [&str; 6] = ["'s", "'m", "'re", "'ve", "'ll", "'d"];

/// Whether `text` reads as English, for an English-only model when no engine said which language it
/// heard. Such a model rewrites other languages, so a doubt counts as no:
///
/// 1. Each word is a listed English word, or has a capital as a name does.
/// 2. Names are at most half of the words.
/// 3. Something proves English: a word of [`GRAMMAR`], or three listed words or more with one that
///    only English writes, or with no name and two different words of [`WEAK_GRAMMAR`].
///
/// Fillers and numbers do not count, so the rules that drop fillers cannot change the answer.
// shortcut: word lists, so English with a lower-case word that is not listed, or with no proof
// ("Milk and eggs."), is left as it was. Raise the SCOWL size in `scripts/english_words.sh`, or try
// a language detector again, when people report English that was not cleaned.
pub fn reads_as_english(text: &str) -> bool {
    let has = |list: &str, word: &str| list.split_ascii_whitespace().any(|known| known == word);
    let listed = |word: &str| {
        ONLY_ENGLISH.contains(word)
            || SHARED_ENGLISH.contains(word)
            || has(GRAMMAR, word)
            || has(ABBREVIATIONS, word)
    };
    // A letter and its accent mark are one letter, not two words.
    let text: String = text.nfc().collect();
    let (mut words, mut names) = (0, 0);
    let (mut grammar, mut only, mut two_weak) = (false, false, false);
    let mut weak = None;
    for chunk in text.split_whitespace().filter(|chunk| !is_address(chunk)) {
        for word in chunk.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '’')) {
            let word = word.trim_matches(['\'', '’']);
            // A number, or a code such as "A4".
            if word.is_empty() || word.contains(char::is_numeric) {
                continue;
            }
            let lower = word.to_lowercase().replace('’', "'");
            // A letter alone says nothing, except "a" and "I".
            if FILLERS.contains(&lower.as_str()) || lower.len() == 1 && lower != "a" && lower != "i"
            {
                continue;
            }
            let capital = word.chars().any(char::is_uppercase);
            let stem = CLITICS.iter().find_map(|end| lower.strip_suffix(end));
            if listed(&lower) || stem.is_some_and(listed) {
                words += 1;
                grammar |= has(GRAMMAR, lower.strip_suffix("'s").unwrap_or(&lower))
                    || has(GRAMMAR, &lower);
                only |= !capital && ONLY_ENGLISH.contains(lower.as_str());
                if has(WEAK_GRAMMAR, &lower) {
                    two_weak |= weak.as_ref().is_some_and(|seen| *seen != lower);
                    weak = Some(lower);
                }
            } else if capital && word.chars().all(is_latin) {
                names += 1;
            } else {
                return false;
            }
        }
    }
    names <= words && (grammar || words >= 3 && (only || two_weak && names == 0))
}

/// An address or a file name, such as "ana@example.com" or "notes.txt".
fn is_address(chunk: &str) -> bool {
    let parts: Vec<&str> = chunk.split('.').collect();
    chunk.contains('@')
        || chunk.contains("://")
        || parts.windows(2).any(|pair| {
            pair[0].ends_with(char::is_alphanumeric) && pair[1].starts_with(char::is_alphanumeric)
        })
}

fn is_latin(c: char) -> bool {
    c < '\u{250}' || ('\u{1e00}'..'\u{1f00}').contains(&c) || c == '’'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_text_reads_as_english_with_names_and_loanwords() {
        for text in [
            "Hello there.",
            "We meet at the café tomorrow.",
            "We meet at the cafe\u{301}.",
            "Send me your résumé.",
            "The naïve answer is at 5 pm",
            "I flew to São Paulo",
            "Call Ben about the van and the bin",
            "Sounds good, thanks!",
            "I’m on my way.",
            "Write to ana@example.com about the invoice",
            "um, we should, er, meet at 10:30 in room B2",
        ] {
            assert!(reads_as_english(text), "{text}");
        }
    }

    #[test]
    fn short_plain_english_reads_as_english() {
        for text in [
            "He was in a rush.",
            "She's at home.",
            "I'd love to go.",
            "Hi, can we talk?",
            "I was late.",
            "I am busy.",
            "He is a nurse.",
            "We were so happy.",
            "Are we done?",
            "I want to go.",
            "We meet at ten.",
            "My battery is low.",
        ] {
            assert!(reads_as_english(text), "{text}");
        }
    }

    // Nothing in these says they are not another language, so they are kept as they are.
    #[test]
    fn english_with_no_proof_is_left_alone() {
        for text in [
            "Let me in.",
            "Any ideas?",
            "My bad.",
            "um hello",
            "i flew to são paulo",
        ] {
            assert!(!reads_as_english(text), "{text}");
        }
    }

    #[test]
    fn other_languages_do_not_read_as_english() {
        for text in [
            "ich komme morgen nach hause",
            "hola como estas nos vemos",
            "no me digas",
            "je serai là demain matin",
            "ci vediamo domani",
            "vejo você amanhã",
            "dat is in orde",
            "das ist so cool, thanks",
            "I morgon kommer jag",
            "jeg kommer i morgen",
            "to jest bardzo dobre",
            "saya akan datang besok",
            "Привет, как дела",
            "12:30",
            "",
        ] {
            assert!(!reads_as_english(text), "{text}");
        }
    }

    // Every input that a review of the word lists found read as English.
    #[test]
    fn other_languages_with_words_english_also_has_do_not_read_as_english() {
        for text in [
            "I bambini giocano nel parco.",
            "I dag kommer han.",
            "I potem poszliśmy spać.",
            "Han bor I oslo.",
            "han bor i oslo",
            "Porto I libri.",
            "porto i libri",
            "Kawa I herbata.",
            "kawa i herbata",
            "Also was machen wir am Montag",
            "¿Has visto a Juan hoy?",
            "My mamy czas.",
            "like, buenos dias",
            "you know, buenos dias",
            "Or, voilà tout.",
            "Let op!",
            "Maria are bani.",
            "Kirim email ke Budi",
            "Komm her.",
            "Meu time ganhou ontem",
            "Aquest any anirem",
            "Just det",
            "Kass on must.",
            "Das Haus am See.",
            "Wir treffen uns am See.",
            "See on hea.",
            "Ran an die Arbeit!",
            "Geh mal ran.",
            "Han kom dog sent.",
            "Han dog i går.",
            "Takk for en fin gave.",
            "Vi kan love deg det.",
            "De ble veldig sure.",
            "Me late mucho.",
            "O cachorro late muito.",
            "Hij lost alles op.",
            "Hij went snel.",
            "J'habite à Nice.",
            "Mon forfait Free.",
            "C'est mon but.",
            "Un beau but.",
            "Vi skal have kaffe.",
            "Vi kan give ham tid.",
            "Send meg en melding.",
            "Hilfe in Not.",
            "Zur Not am Montag.",
            "Mijn been doet pijn.",
            "Hij meet de kamer.",
            "Idemo na more.",
            "Ruf mal die IT an.",
            "Druck das in A4.",
            "Sonate in A-Moll.",
            "Stampa in A4.",
            "Traffico in A1.",
            "Print dit in A4.",
            "He, is dat goed?",
            "He, was dat leuk!",
            "Entra in, a presto.",
            "Andiamo in. A domani!",
            "Kapitel I am Montag.",
            "Abschnitt I: am Ende.",
            "Estem just a temps.",
            "Arribo just a les tres.",
            "er ist in not",
            "er ist am see",
            "wir treffen uns um acht am see",
            "det er en and",
            "det er dog fint",
            "det er en fin gave",
            "er is een probleem met mijn been",
            "um cachorro late",
            "quero um look novo",
        ] {
            assert!(!reads_as_english(text), "{text}");
        }
    }

    #[test]
    fn dropping_the_fillers_does_not_change_the_answer() {
        for text in [
            "um, we should meet on Friday",
            "I, uh, think so",
            "er ist am see",
            "um cachorro late",
            "hmm, let me in",
        ] {
            let ruled = crate::cleanup::clean(text, &crate::cleanup::Options::default());
            assert_eq!(reads_as_english(text), reads_as_english(&ruled), "{text}");
        }
    }

    #[test]
    fn the_list_has_at_least_90_unique_languages() {
        assert!(LANGUAGES.len() >= 90);
        for (index, (code, _)) in LANGUAGES.iter().enumerate() {
            assert!(
                LANGUAGES[index + 1..]
                    .iter()
                    .all(|(other, _)| other != code),
                "{code}"
            );
        }
    }

    #[test]
    fn spanish_german_and_japanese_are_there() {
        assert_eq!(name("es"), Some("Spanish"));
        assert_eq!(name("de"), Some("German"));
        assert_eq!(name("ja"), Some("Japanese"));
        assert_eq!(name("xx"), None);
    }

    #[test]
    fn only_auto_and_known_codes_are_setting_values() {
        assert!(is_setting_value("auto"));
        assert!(is_setting_value("en"));
        assert!(is_setting_value("yue"));
        assert!(!is_setting_value("xx-invalid"));
        assert!(!is_setting_value(""));
        assert!(!is_setting_value("EN"));
    }

    #[test]
    fn the_picker_puts_recent_codes_first_then_english_then_the_rest_by_name() {
        let order = picker_order(&["ja".to_owned(), "xx".to_owned(), "es".to_owned()]);
        assert_eq!(&order[..4], ["ja", "es", "en", "af"]);
        assert_eq!(order.len(), LANGUAGES.len());
    }

    #[test]
    fn choosing_a_language_moves_it_to_the_front_and_keeps_five() {
        let recent: Vec<String> = ["a", "b", "c", "d", "e"].map(str::to_owned).to_vec();
        assert_eq!(push_recent(&recent, "c"), ["c", "a", "b", "d", "e"]);
        assert_eq!(push_recent(&recent, "z"), ["z", "a", "b", "c", "d"]);
        assert_eq!(push_recent(&recent, AUTO), recent);
    }
}
