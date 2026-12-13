use super::*;

#[test]
fn letters_fold_to_the_models_alphabet_and_other_words_are_left_alone() {
    let ids =
        |word: &str| encode(word).map(|ids| ids.iter().map(|&id| id as u8).collect::<Vec<_>>());
    assert_eq!(ids("ab"), Some(vec![3, 4]));
    assert_eq!(ids("O'Brien"), ids("o'brien"));
    assert_eq!(ids("Siân"), ids("sian"));
    assert_eq!(ids("Nyong’o"), ids("nyong'o"));
    assert_eq!(ids("x-ray").map(|ids| ids[1]), Some(2));
    for refused in [
        "",
        "-",
        "'",
        "R2D2",
        "naïve café",
        "東京",
        &"a".repeat(MAX_LETTERS + 1),
    ] {
        assert_eq!(encode(refused), None, "{refused}");
    }
    assert!(encode(&"a".repeat(MAX_LETTERS)).is_some());
}

#[test]
fn ctc_drops_blanks_and_neighbouring_repeats() {
    let id = |c: char| PHONEMES.chars().position(|p| p == c).unwrap() as i64;
    let (p, e, t, l, stress) = (id('p'), id('ə'), id('t'), id('l'), id('ˈ'));
    // p p _ ə ə t ˈ ɛ l l _ _
    let slots = [p, p, 0, e, e, t, stress, id('ɛ'), l, l, 0, 0];
    assert_eq!(collapse(&slots), "pətˈɛl");
    // A blank between two equal phonemes keeps both: "ll" in a split word.
    assert_eq!(collapse(&[l, 0, l]), "ll");
    assert_eq!(collapse(&[0, 0, 99, -1]), "");
}

/// 100 names, brands, and tech words no lexicon has, with hand-written US pronunciations in
/// misaki's phonemes (a flap is `T`).
#[cfg(feature = "heavy")]
const GUARD: [(&str, &str); 100] = [
    ("Patel", "pətˈɛl"),
    ("Nguyen", "wˈɪn"),
    ("Siobhan", "ʃəvˈɔn"),
    ("Saoirse", "sˈɜɹʃə"),
    ("Niamh", "nˈiv"),
    ("Aoife", "ˈifə"),
    ("Joaquin", "wɑkˈin"),
    ("Xavier", "zˈAviəɹ"),
    ("Chaudhry", "ʧˈWdɹi"),
    ("Krishnan", "kɹˈɪʃnən"),
    ("Priyanka", "pɹijˈɑŋkə"),
    ("Srinivasan", "sɹˌinəvˈɑsən"),
    ("Ramesh", "ɹəmˈAʃ"),
    ("Deepika", "dˈipɪkə"),
    ("Yusuf", "jˈusəf"),
    ("Zhang", "ʤˈɑŋ"),
    ("Tanaka", "tənˈɑkə"),
    ("Yamamoto", "jˌɑməmˈOTO"),
    ("Takahashi", "tˌɑkəhˈɑʃi"),
    ("Kowalski", "kəwˈɑlski"),
    ("Schwarzenegger", "ʃwˈɔɹtsənˌɛɡəɹ"),
    ("Hernandez", "həɹnˈændɛz"),
    ("Zendaya", "zɛndˈAə"),
    ("Nadella", "nədˈɛlə"),
    ("Pichai", "pɪʧˈI"),
    ("Zuckerberg", "zˈʌkəɹbˌɜɹɡ"),
    ("Bezos", "bˈAzOs"),
    ("Kaczynski", "kəʧˈɪnski"),
    ("Tchaikovsky", "ʧIkˈɔfski"),
    ("Jamal", "ʤəmˈɑl"),
    ("Aaliyah", "əlˈiə"),
    ("Giannis", "jˈɑnɪs"),
    ("Okonkwo", "OkˈɑŋkwˌO"),
    ("Adebayo", "ˌædəbˈIO"),
    ("Mbappe", "ᵊmbˈæpA"),
    ("Ibrahimovic", "ˌibɹəhˈimOvɪʧ"),
    ("Rodriguez", "ɹɑdɹˈiɡɛz"),
    ("Gonzalez", "ɡənzˈɑlɛz"),
    ("Ramirez", "ɹəmˈiɹɛz"),
    ("Oyelaran", "ˌOjəlˈɑɹən"),
    ("Kwame", "kwˈɑmA"),
    ("Anjali", "ˈʌnʤəli"),
    ("Sanjay", "sˈænʤA"),
    ("Arjun", "ˈɑɹʤun"),
    ("Kavya", "kˈɑvjə"),
    ("Tiwari", "tɪwˈɑɹi"),
    ("Mukherjee", "mˈʊkəɹʤi"),
    ("Banerjee", "bˈænəɹʤi"),
    ("Kubernetes", "kˌubəɹnˈɛTiz"),
    ("Hushpen", "hˈʌʃpˌɛn"),
    ("GitHub", "ɡˈɪthˌʌb"),
    ("GitLab", "ɡˈɪtlˌæb"),
    ("Rustacean", "ɹʌstˈAʃən"),
    ("TensorFlow", "tˈɛnsəɹflˌO"),
    ("PyTorch", "pˈItˌɔɹʧ"),
    ("HuggingFace", "hˈʌɡɪŋfˌAs"),
    ("WebAssembly", "wˈɛbəsˌɛmbli"),
    ("Spotify", "spˈɑTəfˌI"),
    ("Shopify", "ʃˈɑpəfˌI"),
    ("Duolingo", "dˌuOlˈɪŋɡO"),
    ("Grubhub", "ɡɹˈʌbhˌʌb"),
    ("TikTok", "tˈɪktˌɑk"),
    ("WhatsApp", "wˈʌtsˌæp"),
    ("Figma", "fˈɪɡmə"),
    ("Debian", "dˈɛbiən"),
    ("Elasticsearch", "ɪlˈæstɪksˌɜɹʧ"),
    ("Redis", "ɹˈɛdɪs"),
    ("Django", "ʤˈæŋɡO"),
    ("Grafana", "ɡɹəfˈɑnə"),
    ("Ansible", "ˈænsəbᵊl"),
    ("Jira", "ʤˈiɹə"),
    ("Trello", "tɹˈɛlO"),
    ("Zapier", "zˈæpiəɹ"),
    ("Vercel", "vəɹsˈɛl"),
    ("Supabase", "sˈupəbˌAs"),
    ("Webpack", "wˈɛbpˌæk"),
    ("localhost", "lˈOkəlhˌOst"),
    ("dropdown", "dɹˈɑpdˌWn"),
    ("livestream", "lˈIvstɹˌim"),
    ("microservices", "mˈIkɹOsˌɜɹvɪsɪz"),
    ("Pokemon", "pˈOkimˌɑn"),
    ("Lululemon", "lˌululˈɛmən"),
    ("Hyundai", "hˈʌndA"),
    ("Porsche", "pˈɔɹʃə"),
    ("Huawei", "wˈɑwA"),
    ("Xiaomi", "ʃˈWmi"),
    ("Qualcomm", "kwˈɑlkˌɑm"),
    ("Nintendo", "nɪntˈɛndO"),
    ("Mitsubishi", "mˌɪtsubˈiʃi"),
    ("Ikea", "Ikˈiə"),
    ("Moet", "mOˈɛt"),
    ("Gruyere", "ɡɹujˈɛɹ"),
    ("Rakuten", "ɹˈɑkutˌɛn"),
    ("Lyft", "lˈɪft"),
    ("Postgres", "pˈOstɡɹɛs"),
    ("Nginx", "ˌɛnʤɪnˈɛks"),
    ("Vite", "vˈit"),
    ("Kafka", "kˈɑfkə"),
    ("Cloudflare", "klˈWdflˌɛɹ"),
    ("Ollama", "Olˈɑmə"),
];

#[cfg(feature = "heavy")]
fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(ca != cb));
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// The ONNX Runtime library of `cargo xtask tts-runtime`, through `HUSHPEN_TTS_RUNTIME_DIR`.
/// The time is the second load: in the worker, sherpa-onnx has opened the library already.
#[cfg(feature = "heavy")]
fn load() -> (NeuralOov, std::time::Duration) {
    let dir = std::env::var_os(crate::runtime::DIR_ENV)
        .unwrap_or_else(|| panic!("set {} to the runtime folder", crate::runtime::DIR_ENV));
    let library = Path::new(&dir).join(crate::runtime::ONNXRUNTIME);
    let start = std::time::Instant::now();
    NeuralOov::load(&library).unwrap();
    println!("first load, library included: {:?}", start.elapsed());
    let start = std::time::Instant::now();
    let model = NeuralOov::load(&library).unwrap();
    (model, start.elapsed())
}

/// Guard: the model reads the 100 words close to a person, fast, and caches each word.
#[cfg(feature = "heavy")]
#[test]
fn unknown_names_and_brands_read_like_a_person_reads_them() {
    let (model, load) = load();
    let (mut errors, mut length, mut right, mut times) = (0, 0, 0, Vec::new());
    for (word, expected) in GUARD {
        let start = std::time::Instant::now();
        let got = model.phonemes(word).unwrap_or_default();
        times.push(start.elapsed());
        let got: Vec<char> = got.replace('ɾ', "T").replace('ʔ', "t").chars().collect();
        let expected: Vec<char> = expected.chars().collect();
        errors += distance(&got, &expected);
        length += expected.len();
        right += usize::from(got == expected);
        println!(
            "{word:16} {:24} {}",
            got.iter().collect::<String>(),
            expected.iter().collect::<String>()
        );
    }
    times.sort();
    let median = times[times.len() / 2];
    let per = errors as f64 / length as f64 * 100.0;
    println!("load {load:?}, median {median:?}, PER {per:.1}%, {right} of 100 exact");
    assert!(
        per <= PER_LIMIT,
        "phoneme error rate {per:.1}% is over {PER_LIMIT}%"
    );
    assert!(
        right >= RIGHT_LIMIT,
        "{right} words exact, fewer than {RIGHT_LIMIT}"
    );
    assert!(
        median < std::time::Duration::from_millis(5),
        "median {median:?} per word"
    );
    assert!(
        load < std::time::Duration::from_millis(200),
        "load took {load:?}"
    );

    let start = std::time::Instant::now();
    assert_eq!(model.phonemes("Patel"), model.phonemes("PATEL"));
    assert!(
        start.elapsed() < std::time::Duration::from_micros(200),
        "a cached word ran again"
    );
    assert_eq!(model.phonemes("R2D2"), None);
}

/// The shipped model reads these at 21.7% phoneme errors with 30 words exact (2026-12-13;
/// espeak-ng through misaki: 21.5% and 29). A worse model fails.
#[cfg(feature = "heavy")]
const PER_LIMIT: f64 = 24.0;
#[cfg(feature = "heavy")]
const RIGHT_LIMIT: usize = 27;
