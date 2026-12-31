//! The languages whisper can decode, and the `dictation.language` setting value that picks one.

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

/// Everyday English words that are not everyday words of another language in Latin letters.
const ENGLISH: &str = "about after again agree almost already although always and another anyone \
    anything aren't around arrived ask asked away back because been before being better between \
    bigger both bought breakfast bring broke brought busy but buy call called came can't cannot \
    check closed cold coming could couldn't day delayed did didn't died does doesn't dog doing \
    don't done down during each early easy eating enough ever every everyone everything feel feels \
    felt few finished flew flies forgot found free friend friends from gave get gets getting give \
    gives goes going gone good got great happened happy hasn't have haven't having he'd he'll he's \
    heard hello here here's him his hope how how's hurts i'd i'll i'm i've if into isn't it it'll \
    it's its keep kept keys kidding knew know knows late leave left let's like liked likes little \
    look looked looking looks lost love loves made make makes making many maybe meet mom money \
    more morning moved much must need needs never new next nice night not nothing now old only \
    opened other our out paid people phone played playing plays please ran reading ready really \
    right running said saw say saying says see seeing seem seems send she she'd she'll she's \
    should shouldn't sick since sleeping some someone something sometimes soon sounds started stay \
    stopped sure take takes taking talk talking tell tells than thank thanks that that'll that's \
    the their them then there there's these they they'd they'll they're they've thing think thinks \
    this those though thought tired today together told tomorrow tonight too took tried try trying \
    until up very visit wait waiting walk walking wanted wants wasn't way we'd we'll we're we've \
    well went were weren't what what's when where where's which while who who's why window with \
    without won't work worked working works worries would wouldn't write writing wrong wrote yes \
    yesterday yet you you'd you'll you're you've your";

/// English words that other languages use too.
const SHARED: &str = "a all also am an any are as at be by can do email for had has he her i in is \
    just last let man me my no of on one or over so time to us want was we week will";

/// Words that other languages use too, but that only English writes next to each other.
const PAIRS: [&str; 23] = [
    "any ideas",
    "any news",
    "any time",
    "can i",
    "can we",
    "email me",
    "he has",
    "he is",
    "he was",
    "i am",
    "i can",
    "i had",
    "i will",
    "in a",
    "just a",
    "let me",
    "let us",
    "my bad",
    "my name",
    "time to",
    "want to",
    "we can",
    "we had",
];

/// Everyday words of other languages in Latin letters that are not English words.
const OTHER: &str = "ich du er sie wir ihr und oder aber nicht das der den dem ein eine einen ist \
    mit auf zu für auch wie noch schon heute morgen ja nein kein danke bitte habe kann mir \
    mich dich het een niet ik je jij wij zij dat maar ook voor naar zijn heb heeft dit deze nog le \
    les des du une est tu il elle nous vous ne avec dans qui que ce cette bonjour merci oui demain \
    très suis el los las y pero como con por para sí yo él ella nos está estoy hola gracias mañana \
    mi lo gli che sono ciao grazie ci domani questo questa não você eu ele ela uma um para \
    obrigado obrigada amanhã isso jest nie się że jak tak czy dziękuję och att jag inte ett som på \
    är og jeg ikke et så har morgon";

/// Whether `text` reads as English, for an English-only model when no engine said which language it
/// heard. It takes an English word or pair, more English than other words, and one known word in
/// five. A capital "I" says nothing: it is a word of other languages, and the rules write it.
// shortcut: word lists, so a few words with no listed one ("milk, eggs") do not read as English.
// Use a language detector when a person reports a short English text that was left alone.
pub fn reads_as_english(text: &str) -> bool {
    let listed = |list: &str, word: &str| list.split_ascii_whitespace().any(|known| known == word);
    let (mut english, mut shared, mut other, mut words) = (0, 0, 0, 0);
    let (mut pair, mut last) = (false, String::new());
    for word in text.split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '’')) {
        let word = word.trim_matches(['\'', '’']);
        if word.is_empty() {
            continue;
        }
        words += 1;
        let lower = word.to_lowercase().replace('’', "'");
        if listed(ENGLISH, &lower) {
            english += 1;
        } else if listed(SHARED, &lower) {
            shared += 1;
        } else if listed(OTHER, &lower) {
            other += 1;
        }
        pair |= PAIRS.contains(&format!("{last} {lower}").as_str());
        last = lower;
    }
    (english > 0 || pair) && english + shared > other && (english + shared) * 5 >= words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_text_reads_as_english_with_names_and_loanwords() {
        for text in [
            "Hello there.",
            "We meet at the café tomorrow.",
            "Send me your résumé.",
            "The naïve answer is at 5 pm",
            "I flew to São Paulo",
            "Visit São Paulo soon",
            "Call Ben about the van and the bin",
            "Sounds good, thanks!",
            "I’m on my way.",
            "Email me at example.com",
        ] {
            assert!(reads_as_english(text), "{text}");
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
    fn other_languages_with_words_english_also_has_do_not_read_as_english() {
        for text in [
            "I bambini giocano nel parco.",
            "I dag kommer han.",
            "I potem poszliśmy spać.",
            "Han bor I oslo.",
            "Porto I libri.",
            "Kawa I herbata.",
            "Also was machen wir am Montag",
            "¿Has visto a Juan hoy?",
            "My mamy czas.",
            "Or, voilà tout.",
            "Let op!",
            "Maria are bani.",
            "Kirim email ke Budi",
            "Komm her.",
            "Meu time ganhou ontem",
            "Aquest any anirem",
            "Just det",
        ] {
            assert!(!reads_as_english(text), "{text}");
        }
    }

    #[test]
    fn short_plain_english_reads_as_english() {
        for text in [
            "He was in a rush.",
            "She's at home.",
            "I'd love to go.",
            "Hi, can we talk?",
            "Sure, no problem.",
            "I was late.",
            "I am busy.",
            "He is a nurse.",
            "My name is John.",
            "Just a moment.",
            "We were so happy.",
            "Are we done?",
            // Their only words of English are ones that other languages use too.
            "Let me in.",
            "Any ideas?",
            "My bad.",
            "He has a cold.",
            "I want to go.",
        ] {
            assert!(reads_as_english(text), "{text}");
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
