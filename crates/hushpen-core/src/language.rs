//! The languages whisper can decode, the `dictation.language` setting value that picks one, and
//! the check that a text is English.

use unicode_normalization::UnicodeNormalization;

mod features;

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

/// Fallback for raw text with no language from the speaker or recognizer.
/// The model trained by scripts/train_english.rs scores character trigrams,
/// words and adjacent pairs. The whole text must read as English, and no
/// sentence in it may clearly read as another language.
pub fn reads_as_english(text: &str) -> bool {
    let mut text: String = text.trim().nfc().collect();
    // The model distinguishes the pronoun I from the letter i. A recognizer
    // may return an entirely lowercase transcript. Never capitalize interior
    // occurrences (also conjunctions and prepositions in other languages).
    if text
        .strip_prefix('i')
        .is_some_and(|s| s.starts_with(char::is_whitespace))
    {
        text.replace_range(..1, "I");
    }
    // The compact model was trained on Latin text. Other scripts must not
    // turn into accidental matches when their characters are hashed. A Greek
    // letter on its own is a symbol, as in "the angle is θ".
    let other_script = text.split(|c: char| !c.is_alphabetic()).any(|word| {
        let mut chars = word.chars();
        let symbol = matches!(
            (chars.next(), chars.next()),
            (Some('\u{0370}'..='\u{03ff}'), None)
        );
        !symbol
            && word
                .chars()
                .any(|c| c > '\u{024f}' && !('\u{1e00}'..='\u{1eff}').contains(&c))
    });
    // A signature supplies no evidence in either direction. Only skip a
    // separate final line, never a standalone selection or a sentence.
    let body = text.as_str();
    let body = body
        .rsplit_once('\n')
        .filter(|(_, last)| signature(last))
        .map_or(body, |(body, _)| body);
    !other_script && !sentences(body).any(reads_as_another_language) && evidence(body).english
}

fn signature(line: &str) -> bool {
    let title_case = |word: &str| {
        word.starts_with(char::is_uppercase) && word.chars().skip(1).all(char::is_lowercase)
    };
    // A signature can include a comma-separated city, state and country.
    let mut parts = line.split(',');
    let words: Vec<_> = parts
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .take(5)
        .collect();
    if !parts.all(|part| !part.trim().is_empty() && part.split_whitespace().all(title_case)) {
        return false;
    }
    matches!(words.as_slice(), [first, middle @ .., last]
        if middle.len() <= 2 && title_case(first) && title_case(last)
            && middle.iter().all(|word| title_case(word)
                || word.chars().count() <= 3 && word.chars().all(char::is_lowercase)))
}

/// Sentences and lines. A period before a space, closing quote or capital ends one, so
/// `README.md` stays whole.
fn sentences(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = rest
            .char_indices()
            .find(|&(at, c)| {
                c == '\n'
                    || matches!(c, '.' | '!' | '?' | '…')
                        && rest[at + c.len_utf8()..].chars().next().is_none_or(|next| {
                            next.is_whitespace()
                                || next.is_uppercase()
                                || matches!(next, '"' | '\'' | '”' | '’' | '»' | ')' | ']')
                        })
            })
            .map_or(rest.len(), |(at, c)| at + c.len_utf8());
        let (sentence, after) = rest.split_at(end);
        rest = after;
        Some(sentence)
    })
}

/// Whether `sentence` leans clearly away from English. One word of two or more
/// letters says too little, which covers short replies and "e.g.".
fn reads_as_another_language(sentence: &str) -> bool {
    // Links, addresses and file names belong to no language.
    let prose: Vec<_> = sentence
        .split_whitespace()
        .filter(|token| {
            !token
                .trim_matches(|c: char| !c.is_alphanumeric())
                .contains(['.', '/', '\\', '@', '_'])
        })
        .collect();
    let sentence = prose.join(" ");
    let words = sentence
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| word.chars().nth(1).is_some())
        .count();
    // shortcut: a two-word foreign sentence such as "Bis morgen." can still pass,
    // because English terms such as "iOS app" score as low. Retrain the
    // classifier if such a sentence gets rewritten.
    let limit = if words == 2 && !sentence.ends_with(['.', '!', '?']) {
        -45
    } else {
        -25
    };
    words >= 2 && evidence(&sentence).score <= limit
}

struct Evidence {
    score: i64,
    english: bool,
}

/// Require both a strong word and context. Short fragments with little context
/// need stronger evidence per word.
fn evidence(text: &str) -> Evidence {
    use features::{Feature, SIZE};
    const WEIGHTS: &[u8; SIZE] = include_bytes!("language/english.bin");
    const CONTEXT: &[u8; 3 * SIZE / 8] = include_bytes!("language/context.bin");
    let seen = |index: usize| CONTEXT[index / 8] & (1 << (index % 8)) != 0;

    let (mut score, mut word, mut strongest) = (0i64, 0i64, 0i64);
    let (mut words, mut common) = (0i64, 0i64);
    let mut negative = false;
    let mut phrase = false;
    let mut names = 0;
    let mut positive_words = 0;
    let mut distinctive_second = false;
    let mut english_prefix = false;
    let mut strong_reply = false;
    features::features(text, |index, kind| {
        let weight = i64::from(WEIGHTS[index] as i8);
        score += weight;
        match kind {
            Feature::Pair => {
                if seen(index) {
                    common += 1;
                }
                phrase |= seen(2 * SIZE + index);
                if words == 2 {
                    english_prefix = phrase && !negative;
                }
            }
            Feature::Trigram => word += weight,
            Feature::Word(capital) => {
                // With just one word after a hesitation, require the spelling
                // and the whole word to agree before trusting that word.
                if words == 1 {
                    strong_reply = word > 0 && weight > 0 && word + weight >= 38;
                }
                word += weight;
                // Names in a sentence can come from any language.
                if capital && words > 0 && word < 0 {
                    names -= word;
                }
                negative |= word < -5;
                if word > 0 {
                    positive_words += 1;
                }
                strongest = strongest.max(word);
                if seen(SIZE + index) {
                    strongest = strongest.max(40);
                    distinctive_second |= words == 1;
                }
                word = 0;
                words += 1;
            }
        }
    });
    // Scores are log odds scaled by 12 with an intercept of -60. A pair
    // common in English can stand on its own even when both words are loans.
    // Keep the original score for the sentence veto. Otherwise every word
    // after the first in an uppercase sentence can masquerade as a name.
    let sentence_score = score;
    score += names;
    let strong = strongest >= 38
        || common >= 3 && score >= 100
        || common >= 2 && phrase && positive_words == words;
    let context = common >= 2
        || score >= 135
        || !negative && (common > 0 || score >= 90 || words == 2 && score >= 80);
    // Short requests have few pairs to score. A familiar opening can carry
    // a rare final word, but never discard a negative word at the start.
    let short = match words {
        2 => {
            phrase && (!negative || distinctive_second) && sentence_score > 0
                || positive_words == 2 && sentence_score >= 50
                || strong_reply
                    && sentence_score > 0
                    && text.split_whitespace().next().is_some_and(|first| {
                        crate::cleanup::rules::FILLERS
                            .contains(&first.trim_end_matches(',').to_ascii_lowercase().as_str())
                    })
        }
        3 => {
            english_prefix && !text.contains(',') && names == 0 && sentence_score >= 30
                || !negative && (common > 0 || distinctive_second) && sentence_score >= 40
        }
        4 => {
            (strong || positive_words == words) && common > 0 && sentence_score >= 90 && names == 0
        }
        _ => false,
    };
    let english = short || words >= 2 && score >= 67 && strong && context;
    Evidence {
        score: sentence_score,
        english,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_messages_and_typing_errors_are_english() {
        for text in [
            "Call me back.",
            "Let me in.",
            "Any ideas?",
            "My bad.",
            "um hello",
            "i flew to são paulo",
            "Sounds good.",
            "Server is down.",
            "Fix the login bug.",
            "Good morning.",
            "No problem.",
            "Count me in.",
            "Wait a minute.",
            "Check my email.",
            "Please send me teh report before noon.",
            "Please download the latest version and send me a screenshot.",
            "My friend's dog.",
            "My brother's car.",
            "That'll work.",
            "What'd he say?",
            "Check this.It's broken.",
            "CALL ME BACK SOON",
        ] {
            assert!(reads_as_english(text), "{text}");
        }
    }

    #[test]
    fn short_messages_in_other_languages_stay_out_of_english_cleanup() {
        assert!(!reads_as_english("日本語です。Sounds good, thanks!"));
        let samples = include_str!("../examples/language_samples.txt");
        let cases = samples.split("\n\n").nth(1).unwrap();
        assert_eq!(cases.lines().count(), 30);
        for text in cases.lines() {
            assert!(!reads_as_english(text), "{text}");
        }
    }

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

    #[test]
    fn ambiguous_openings_do_not_decide_the_language() {
        for text in [
            "um cachorro",
            "er ist",
            "i dag kommer han",
            "i bambini giocano nel parco",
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

    #[test]
    fn signature_with_a_particle_keeps_english() {
        assert!(reads_as_english(
            "Please send me teh report before the meeting tomorrow.\nAna de Souza"
        ));
        assert!(reads_as_english(
            "Please check the spelling.\nMira da Silva, New Delhi, India"
        ));
        assert!(!reads_as_english(
            "Please check the spelling.\nMira da Silva, NO PUEDO IR MAÑANA."
        ));
    }

    #[test]
    fn quoted_foreign_sentence_blocks_english_cleanup() {
        assert!(!reads_as_english(
            "\"Je suis déjà arrivé.\" Please send me the value of θ before the meeting tomorrow."
        ));
    }

    #[test]
    fn uppercase_foreign_sentence_blocks_english_cleanup() {
        assert!(!reads_as_english(
            "Please send me the value of θ before the meeting tomorrow.\nNO PUEDO IR MAÑANA."
        ));
    }

    #[test]
    fn one_sentence_in_another_language_keeps_the_whole_text_out() {
        for text in [
            "Sounds good to me. Dann treffen wir uns morgen.",
            "Can you check this for me? Creo que el cliente no va a aceptar el precio nuevo.",
            "Please send me the report before noon. Ich habe keine Zeit dafür. Das klingt gut für mich.",
            "Please download the latest version and send me a screenshot.\n\nIch kann morgen leider nicht kommen",
            "Thanks for the update on the release.Kannst du mir das schicken?",
            "Can you check this for me before the meeting? Nos vemos el lunes.",
        ] {
            assert!(!reads_as_english(text), "{text}");
        }
    }

    #[test]
    fn short_sentences_names_and_abbreviations_keep_english() {
        for text in [
            "Ok. Sure thing. Can you send me the report?",
            "Sounds good. Thanks! See you at 5 p.m. tomorrow.",
            "Use a shared folder, e.g. the one we made, i.e. the new one.",
            "I spoke with Dr. Smith about the U.S. launch of the app.",
            "Please update README.md and send it to ana@example.com today.",
            "Hi Priyanka,\n\nCan you check this for me today?\n\nBest regards,\nSuraj Mandal",
            "Can you check this page for me today?\nhttps://github.com/samhqapp/hushpen",
            "The new build of the iOS app is ready for you to test.\niOS app",
        ] {
            assert!(reads_as_english(text), "{text}");
        }
    }

    #[test]
    fn a_lone_greek_letter_is_a_symbol_and_greek_words_are_not() {
        assert!(reads_as_english("The angle is θ and the constant is π"));
        assert!(!reads_as_english(
            "Sounds good to me, thanks. Καλημέρα σας."
        ));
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
            "you know, hallo!",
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
