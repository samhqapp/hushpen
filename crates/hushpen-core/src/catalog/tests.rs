use super::*;
use serde_json::json;

const IDS: [&str; 8] = [
    SPEECH_UNIFIED,
    SPEECH_DEFAULT,
    "cohere-transcribe-2-nano-q8_0",
    "cohere-transcribe-2-q4_k",
    "tdt_ctc-110m-q8_0",
    "large-v3-turbo-q5_0",
    "small-q5_1",
    "base-q5_1",
];

#[test]
fn phone_models_use_physical_memory_and_keep_the_desktop_catalog() {
    let ids = |memory| {
        phone_models(memory)
            .into_iter()
            .filter(|entry| !entry.is_tinyasr())
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>()
    };
    // The TinyASR packs come first and fit every phone.
    for memory in [960_000_000, u64::MAX] {
        assert!(
            phone_models(memory)
                .iter()
                .map(|entry| entry.id.as_str())
                .take(TINYASR_PACKS.len())
                .eq(TINYASR_PACKS.map(|(id, _)| id))
        );
    }
    let small = [
        "base-q5_1",
        "tdt_ctc-110m-q8_0",
        "small-q5_1",
        SPEECH_DEFAULT,
    ];
    assert_eq!(ids(1_139_999_999), [""; 0]);
    assert_eq!(ids(1_140_000_000), ["base-q5_1"]);
    for memory in [0, 2_055_000_000, 2_909_999_999] {
        assert_eq!(ids(memory), small);
    }
    assert_eq!(
        ids(3_465_000_000),
        [small.as_slice(), &[SPEECH_NANO]].concat()
    );
    let all = [PHONE_SPEECH.as_slice(), &[LLM_EDIT, LLM_CLEANUP]].concat();
    assert_eq!(
        ids(3_999_999_999),
        [small.as_slice(), &[SPEECH_NANO, SPEECH_UNIFIED]].concat()
    );
    for id in PHONE_RETIRED_SPEECH {
        assert!(!PHONE_SPEECH.contains(&id));
        assert!(embedded().whisper(id).is_some(), "{id} has a known file");
    }
    for memory in [4_000_000_000, 5_500_000_000, 8_000_000_000, u64::MAX] {
        assert_eq!(ids(memory), all);
    }
    for entry in phone_models(u64::MAX) {
        let pinned = match entry.kind {
            ModelKind::Speech => embedded().whisper(&entry.id),
            ModelKind::Cleanup => embedded().llm(&entry.id),
            _ => None,
        };
        assert!(std::ptr::eq(entry, pinned.unwrap()));
    }
    assert_eq!(offered(), [LLM_CLEANUP, LLM_EDIT, LLM_GENERAL]);
}

#[test]
fn a_phone_names_every_model_it_has_too_little_memory_for() {
    let large = |memory| {
        phone_models_too_large(memory)
            .into_iter()
            .map(|(entry, size)| (entry.id.as_str(), size))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        large(3_000_000_000),
        [
            (SPEECH_NANO, 4),
            (SPEECH_UNIFIED, 6),
            (LLM_EDIT, 6),
            (LLM_CLEANUP, 6)
        ]
    );
    assert_eq!(large(4_000_000_000), []);
    // Together with the offered ones they are the whole phone catalog, on every phone.
    for memory in [0, 1_000_000_000, 2_500_000_000, 3_700_000_000, u64::MAX] {
        assert_eq!(
            phone_models(memory).len() + large(memory).len(),
            phone_models(u64::MAX).len()
        );
    }
}

#[test]
fn the_phone_default_follows_the_preferred_languages() {
    assert_eq!(PHONE_SPEECH_DEFAULT, "tinyasr-en");
    let pick = |memory, codes: &[&str]| {
        let codes: Vec<_> = codes.iter().map(|code| (*code).to_owned()).collect();
        phone_speech_default(memory, &codes)
    };
    for memory in [960_000_000, 0, 2_055_000_000, u64::MAX] {
        assert_eq!(pick(memory, &[]), PHONE_SPEECH_DEFAULT);
        assert_eq!(pick(memory, &["ca", "hi", "en"]), "tinyasr-hi");
        assert_eq!(pick(memory, &["ca"]), PHONE_SPEECH_DEFAULT);
    }
    assert_eq!(pick(1_000, &[]), PHONE_SPEECH[0]);
    assert_eq!(language_codes(Languages::English), ["en"]);
    assert_eq!(language_codes(Languages::Cohere).len(), 14);
    assert_eq!(language_codes(Languages::European).len(), 25);
    assert_eq!(language_codes(Languages::Multilingual).len(), 100);
}

#[test]
fn phone_cleanup_requires_peak_memory_and_process_headroom() {
    assert_eq!(phone_cleanup_memory(LLM_CLEANUP), Some(1_034_217_728));
    assert_eq!(phone_cleanup_memory(LLM_GENERAL), Some(1_634_217_728));
    assert_eq!(phone_cleanup_memory(SPEECH_DEFAULT), None);
    assert_eq!(phone_cleanup_memory("unknown"), None);
}

#[test]
fn the_embedded_catalog_lists_the_speech_models_in_order() {
    let ids: Vec<_> = embedded().whisper.iter().map(|e| e.id.as_str()).collect();
    let (packs, others) = ids.split_at(TINYASR_PACKS.len());
    assert_eq!(packs, TINYASR_PACKS.map(|(id, _)| id));
    assert_eq!(others, IDS);
}

#[test]
fn every_entry_has_a_hash_a_size_a_language_field_and_a_huggingface_url() {
    for entry in &embedded().whisper {
        let [file] = entry.files.as_slice() else {
            panic!("{} has more than one file", entry.id);
        };
        assert_eq!(file.sha256.len(), 64, "{}", entry.id);
        assert!(file.bytes > 30_000_000, "{}", entry.id);
        if entry.is_tinyasr() {
            assert!(file.file.ends_with(".tzf.gz"), "{}", entry.id);
            assert_eq!(entry.license, "Apache-2.0");
        } else if entry.id == SPEECH_DEFAULT {
            assert_eq!(file.file, "ggml-parakeet-tdt-0.6b-v3-q4_k.bin");
            assert_eq!(entry.languages, Languages::European);
            assert_eq!(entry.license, "CC-BY-4.0");
        } else if entry.id == SPEECH_UNIFIED {
            assert_eq!(file.file, format!("{SPEECH_UNIFIED}.gguf"));
            assert_eq!(entry.languages, Languages::European);
            assert_eq!(entry.license, "OpenMDW-1.1");
        } else if entry.id.starts_with("cohere-transcribe-2") {
            assert_eq!(file.file, format!("{}.gguf", entry.id));
            assert_eq!(entry.languages, Languages::Cohere);
            assert_eq!(entry.license, "Apache-2.0");
        } else if entry.id.starts_with("tdt_ctc-") {
            assert_eq!(file.file, format!("{}.gguf", entry.id));
            assert_eq!(entry.languages, Languages::English);
            assert_eq!(entry.license, "CC-BY-4.0");
        } else {
            assert_eq!(file.file, format!("ggml-{}.bin", entry.id));
            assert_eq!(entry.languages, Languages::Multilingual);
        }
        let prefix = format!("https://{}/", "huggingface.co");
        assert!(file.url.starts_with(&prefix), "{}", entry.id);
        assert!(file.url.ends_with(&file.file), "{}", entry.id);
        let revision = file
            .url
            .split("/resolve/")
            .nth(1)
            .unwrap()
            .split('/')
            .next()
            .unwrap();
        assert_eq!(revision.len(), 40, "{}", entry.id);
        assert!(
            revision.bytes().all(|b| b.is_ascii_hexdigit()),
            "{}",
            entry.id
        );
    }
}

#[test]
fn every_embedded_model_has_its_kind_and_its_details() {
    for kind in ModelKind::ALL {
        let list = match kind {
            ModelKind::Speech => &embedded().whisper,
            ModelKind::SpeechExtra => unreachable!("the catalog has no list of these"),
            ModelKind::Cleanup => &embedded().llm,
            ModelKind::Voice => &embedded().voice,
            ModelKind::VoiceExtra => &embedded().voice_extras,
            ModelKind::Speakers => &embedded().speakers,
        };
        assert!(!list.is_empty(), "{kind:?}");
        for entry in list {
            assert_eq!(entry.kind, kind, "{}", entry.id);
            let info = entry.info.as_ref().unwrap();
            assert!(!info.description.is_empty(), "{}", entry.id);
            assert!(!info.recommended_for.is_empty(), "{}", entry.id);
            assert!((1..=10).contains(&info.speed), "{}", entry.id);
            assert!((1..=10).contains(&info.accuracy), "{}", entry.id);
            assert!(info.ram_idle_bytes >= 80_000_000, "{}", entry.id);
            assert!(info.ram_peak_bytes >= info.ram_idle_bytes, "{}", entry.id);
            assert!(
                [
                    "F32", "F16", "Q5_0", "Q5_1", "Q4_K", "Q4_K_M", "Q8", "Q8_0", "INT8", "INT4",
                    "Q8F16", "None"
                ]
                .contains(&info.quantization.as_str()),
                "{} has an unknown quantization",
                entry.id
            );
            // A quantized file names its format. Plain whisper.cpp files (F16), the Kirinki Edit
            // weights (F32) and the TinyASR packs (INT4) name none.
            let first = entry.files[0].url.to_ascii_lowercase();
            let named = first.contains(&info.quantization.to_ascii_lowercase());
            assert!(
                named
                    || (["F32", "F16", "INT4", "None"].contains(&info.quantization.as_str())
                        && !first.contains("-q")),
                "{} is not {}",
                entry.id,
                info.quantization
            );
            assert!(
                info.source_page.starts_with("https://huggingface.co/"),
                "{}",
                entry.id
            );
            // Kokoro's weights come from its source page, its voices and tokens from
            // sherpa-onnx's export of the same model (D-28). Phonon's voices have their own page.
            let sherpa = "https://huggingface.co/csukuangfj/kokoro-int8-multi-lang-v1_0/";
            for file in &entry.files {
                let repo = info
                    .source_page
                    .trim_start_matches("https://huggingface.co");
                let kokoro = entry.id == crate::kokoro::MODEL_ID && file.url.starts_with(sherpa);
                assert!(
                    (file.url.contains(repo) || kokoro || file.url.starts_with(PHONON_VOICES))
                        && file.url.contains("/resolve/"),
                    "{} is not from its source page",
                    file.file
                );
            }
        }
    }
}

#[test]
fn parakeet_matches_the_verified_download() {
    let expect = [(
        SPEECH_DEFAULT,
        415_611_879,
        "8b205b8b39c6535e153de6fb11c51db46125d45c4f16ba496fe41a0fe71b885e",
    )];
    assert_pinned(&expect);
}

/// Sizes and hashes from the Hugging Face API (`lfs.size`, `lfs.oid`) of ggerganov/whisper.cpp.
#[test]
fn the_added_whisper_variants_match_the_hugging_face_files() {
    let expect = [
        (
            "base-q5_1",
            59_707_625,
            "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        ),
        (
            "small-q5_1",
            190_085_487,
            "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        ),
        (
            "large-v3-turbo-q5_0",
            574_041_195,
            "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        ),
    ];
    assert_pinned(&expect);
}

fn assert_pinned(expect: &[(&str, u64, &str)]) {
    for (id, bytes, sha) in expect {
        let entry = embedded().whisper(id).unwrap();
        let file = &entry.files[0];
        assert_eq!((file.bytes, file.sha256.as_str()), (*bytes, *sha), "{id}");
    }
}

fn offered() -> Vec<&'static str> {
    embedded()
        .offered_llm()
        .iter()
        .map(|entry| entry.id.as_str())
        .collect()
}

#[test]
fn the_cleanup_models_are_pinned_by_size_and_hash() {
    let expect = [
        (
            LLM_EDIT,
            53_975_296,
            "f922296838898c071569e2f032b837e656c46a4d80c376684770111a674c4a1a",
        ),
        (
            LLM_CLEANUP,
            484_219_808,
            "3b41ebe2502cbd03e811d5d16b022f5ab551eda58d62597d152f89535003c634",
        ),
        (
            LLM_GENERAL,
            1_280_835_840,
            "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223",
        ),
    ];
    assert_eq!(embedded().llm.len(), 3);
    for (id, bytes, sha) in expect {
        let entry = embedded().llm(id).unwrap();
        let file = &entry.files[0];
        assert_eq!((file.bytes, file.sha256.as_str()), (bytes, sha), "{id}");
        assert_eq!(file.file, llm_file(id));
        assert!(file.url.starts_with("https://huggingface.co/"), "{id}");
        assert_eq!(entry.license, "Apache-2.0");
    }
}

#[test]
fn every_machine_gets_s1_mini_first_then_kirinki_and_qwen() {
    assert_eq!(offered(), [LLM_CLEANUP, LLM_EDIT, LLM_GENERAL]);
    assert_eq!(embedded().suggested_llm().unwrap().id, LLM_CLEANUP);
    assert_eq!(embedded().chosen_llm("").unwrap().id, LLM_CLEANUP);
    for chosen in [LLM_EDIT, LLM_GENERAL] {
        assert_eq!(embedded().chosen_llm(chosen).unwrap().id, chosen);
    }
    // The license asks for this exact name wherever the model is used.
    assert_eq!(
        embedded().llm(LLM_CLEANUP).unwrap().name,
        "S1-mini by Superwhisper"
    );
}

#[test]
fn a_retired_or_unknown_choice_moves_to_a_suggested_model() {
    let catalog = embedded();
    assert_eq!(catalog.chosen_llm(LLM_GENERAL).unwrap().id, LLM_GENERAL);
    for stored in ["", "nope"] {
        assert_eq!(
            catalog.chosen_llm(stored).unwrap().id,
            LLM_CLEANUP,
            "{stored}"
        );
    }
    assert_eq!(catalog.chosen_llm("gemma-4-e2b").unwrap().id, LLM_CLEANUP);
    for retired in RETIRED_LLM {
        assert!(catalog.llm(retired).is_none(), "{retired}");
    }
}

#[test]
fn no_cleanup_model_is_over_1_5_gb() {
    for entry in &embedded().llm {
        assert!(entry.bytes() <= 1_500_000_000, "{}", entry.id);
    }
}

#[test]
fn exactly_one_model_is_the_default() {
    let defaults: Vec<_> = embedded().whisper.iter().filter(|e| e.default).collect();
    assert_eq!(defaults.len(), 1);
    assert_eq!(embedded().default_whisper(), Some(defaults[0]));
    assert_eq!(defaults[0].id, SPEECH_TINY);
}

#[test]
fn retired_speech_choices_fall_back_without_changing_supported_choices() {
    let catalog = embedded();
    for id in RETIRED_SPEECH.iter().copied().chain(["", "unknown"]) {
        assert!(catalog.whisper(id).is_none(), "{id}");
        assert_eq!(catalog.chosen_speech(id).unwrap().id, SPEECH_TINY, "{id}");
    }
    for id in IDS {
        assert_eq!(catalog.chosen_speech(id).unwrap().id, id);
    }
}

#[test]
fn every_tinyasr_language_is_a_setting_and_is_in_one_pack() {
    let mut seen = HashSet::new();
    for (id, codes) in TINYASR_PACKS {
        assert_eq!(id, format!("tinyasr-{}", codes[0]));
        assert_eq!(
            embedded().whisper(id).unwrap().languages,
            Languages::TinyAsr(codes)
        );
        for code in codes {
            assert!(crate::language::name(code).is_some(), "{code}");
            assert!(seen.insert(*code), "{code} is in two packs");
        }
    }
}

#[test]
fn the_language_picks_the_tinyasr_pack_and_other_models_are_kept() {
    let pick = |stored, language, preferred: &[&str]| {
        let entry = embedded().speech_for(stored, language, preferred.iter().copied());
        entry.unwrap().id.as_str()
    };
    assert_eq!(pick("", "auto", &[]), "tinyasr-en");
    assert_eq!(pick("", "auto", &["en", "hi"]), "tinyasr-en");
    assert_eq!(pick("", "auto", &["ca", "hi", "en"]), "tinyasr-hi");
    assert_eq!(pick("", "de", &["hi"]), "tinyasr-fr");
    assert_eq!(pick("", "ca", &["hi"]), "tinyasr-en");
    assert_eq!(pick("tinyasr-en", "auto", &["hi"]), "tinyasr-en");
    assert_eq!(pick("tinyasr-en", "ru", &["hi"]), "tinyasr-en");
    assert_eq!(pick("tinyasr-en", "ja", &["hi"]), "tinyasr-ja");
    assert_eq!(pick("tinyasr-hi", "ca", &[]), "tinyasr-hi");
    for id in IDS {
        for language in ["auto", "hi", "en"] {
            assert_eq!(pick(id, language, &["hi"]), id);
        }
    }
}

#[test]
fn speech_capabilities_match_the_models() {
    let parakeet = embedded().whisper(SPEECH_DEFAULT).unwrap();
    assert_eq!(PARAKEET_LANGUAGES.len(), 25);
    for code in PARAKEET_LANGUAGES.into_iter().chain(["auto"]) {
        assert!(parakeet.supports_language(code), "{code}");
        assert_eq!(parakeet.language_notice(code), None, "{code}");
    }
    for code in ["hi", "zh", "ja", "ta", "ar", "xx"] {
        assert!(!parakeet.supports_language(code), "{code}");
        assert!(
            parakeet
                .language_notice(code)
                .unwrap()
                .contains("Whisper Large v3 Turbo Q5")
        );
    }
    assert!(!parakeet.supports_translation());
    let cohere = embedded().whisper("cohere-transcribe-2-nano-q8_0").unwrap();
    assert!(cohere.supports_language("ja") && cohere.supports_language("auto"));
    assert!(!cohere.supports_language("hi") && !cohere.supports_translation());
    assert!(
        cohere
            .language_notice("hi")
            .unwrap()
            .contains("Whisper Large v3 Turbo Q5")
    );
    assert!(
        !embedded()
            .whisper(SPEECH_TURBO)
            .unwrap()
            .supports_translation()
    );
    for id in ["small-q5_1", "base-q5_1"] {
        let model = embedded().whisper(id).unwrap();
        assert!(model.supports_translation(), "{id}");
        assert!(model.supports_language("hi"), "{id}");
    }
    for entry in &embedded().whisper {
        assert!(entry.bytes() < 1_500_000_000, "{}", entry.id);
        assert!(entry.info.as_ref().unwrap().ram_peak_bytes < 2_000_000_000);
    }
}

/// A schema 1 speech entry: the field set before kinds and details.
fn old_entry(id: &str, sha: &str, file: &str) -> Value {
    json!({"id": id, "name": "N", "file": file, "bytes": 5, "sha256": sha, "url": "u",
        "license": "MIT", "languages": "english"})
}

/// A schema 2 speech entry with every detail.
fn new_entry(id: &str, file: &str) -> Value {
    let mut entry = old_entry(id, &"a".repeat(64), file);
    let details = json!({"kind": "speech", "description": "D", "speed": 3, "accuracy": 4,
        "quantization": "F16", "ram_idle_bytes": 1000, "ram_peak_bytes": 2000, "recommended_for": "R",
        "source_page": "https://huggingface.co/ggerganov/whisper.cpp"});
    for (key, value) in details.as_object().unwrap() {
        entry[key] = value.clone();
    }
    entry
}

fn parse(value: Value) -> Result<Catalog, String> {
    Catalog::parse(&value.to_string())
}

#[test]
fn a_bad_hash_a_duplicate_or_a_path_in_the_file_name_is_refused() {
    let good = "a".repeat(64);
    let one = |entry: Value| parse(json!({"whisper": [entry]}));
    assert!(one(old_entry("x", &good, "ggml-x.bin")).is_ok());
    assert!(one(old_entry("x", "abc", "ggml-x.bin")).is_err());
    assert!(one(old_entry("x", &"A".repeat(64), "ggml-x.bin")).is_err());
    assert!(one(old_entry("x", &good, "../ggml-x.bin")).is_err());
    let twice = old_entry("x", &good, "f");
    assert!(parse(json!({"whisper": [twice.clone(), twice]})).is_err());
    let same_file = [old_entry("x", &good, "f"), old_entry("y", &good, "f")];
    assert!(
        parse(json!({"whisper": same_file})).is_err(),
        "two models never share a partial download name"
    );
}

#[test]
fn a_schema_1_catalog_parses_without_kinds_or_details() {
    let good = "a".repeat(64);
    let catalog = parse(json!({"whisper": [old_entry("x", &good, "f")]})).unwrap();
    let entry = &catalog.whisper[0];
    assert_eq!(entry.kind, ModelKind::Speech, "the list gives the kind");
    assert_eq!(entry.info, None);
    assert_eq!(entry.bytes(), 5);
}

#[test]
fn schema_2_reads_the_details_and_requires_them() {
    let catalog = parse(json!({"schema": 2, "whisper": [new_entry("x", "f")]})).unwrap();
    let info = catalog.whisper[0].info.clone().unwrap();
    assert_eq!((info.speed, info.accuracy), (6, 8), "in half dots");
    assert_eq!(info.quantization, "F16");
    assert_eq!((info.ram_idle_bytes, info.ram_peak_bytes), (1000, 2000));
    assert_eq!(info.recommended_for, "R");

    let without = |key: &str| {
        let mut entry = new_entry("x", "f");
        entry.as_object_mut().unwrap().remove(key);
        parse(json!({"schema": 2, "whisper": [entry]}))
    };
    for key in [
        "kind",
        "description",
        "speed",
        "accuracy",
        "quantization",
        "ram_idle_bytes",
        "ram_peak_bytes",
        "recommended_for",
        "source_page",
    ] {
        assert!(without(key).is_err(), "{key} is required in schema 2");
    }
    let with = |key: &str, value: Value| {
        let mut entry = new_entry("x", "f");
        entry[key] = value;
        parse(json!({"schema": 2, "whisper": [entry]}))
    };
    assert!(with("speed", json!(0)).is_err());
    assert!(with("accuracy", json!(6)).is_err());
    assert!(with("accuracy", json!(4.3)).is_err(), "only half steps");
    let half = with("speed", json!(0.5)).unwrap();
    assert_eq!(half.whisper[0].info.as_ref().unwrap().speed, 1);
    assert!(
        with("ram_peak_bytes", json!(999)).is_err(),
        "the peak is never under the idle memory"
    );
    assert!(
        with("kind", json!("cleanup")).is_err(),
        "kind matches its list"
    );
    assert!(with("source_page", json!("https://github.com/x")).is_err());
}

#[test]
fn the_kokoro_voice_is_pinned_file_by_file_with_every_file_the_worker_opens() {
    // `riscv64` has no values of its own: an unlisted processor gets the shared file.
    for processor in ["aarch64", "riscv64"] {
        the_kokoro_pins(
            processor,
            "model_uint8.onnx",
            177_464_632,
            "6607a397d77b8514065420b7c1e7320117f7aabfdb45ce15f0050c5b0fe75aea",
        );
    }
    the_kokoro_pins(
        "apple",
        "model_q8f16.onnx",
        86_033_585,
        "04c658aec1b6008857c2ad10f8c589d4180d0ec427e7e6118ceb487e215c3cd0",
    );
    the_kokoro_pins(
        "x86_64",
        "model_fp16.onnx",
        163_234_740,
        "ba4527a874b42b21e35f468c10d326fdff3c7fc8cac1f85e9eb6c0dfc35c334a",
    );
}

#[test]
fn kokoro_states_the_memory_measured_on_each_processor() {
    for (processor, quantization, idle, peak) in [
        ("apple", "Q8F16", 310_000_000, 520_000_000),
        ("aarch64", "INT8", 350_000_000, 800_000_000),
        ("riscv64", "INT8", 350_000_000, 800_000_000),
        ("x86_64", "F16", 350_000_000, 840_000_000),
    ] {
        let catalog = Catalog::parse_for(EMBEDDED, processor).unwrap();
        let entry = catalog.voice(crate::kokoro::MODEL_ID).unwrap();
        let info = entry.info.as_ref().unwrap();
        assert_eq!(
            (
                info.quantization.as_str(),
                info.ram_idle_bytes,
                info.ram_peak_bytes
            ),
            (quantization, idle, peak),
            "{processor}"
        );
    }
}

/// `model_q8f16` is silent where ONNX Runtime calculates float16 as such, so off Apple it is only
/// ever a file to replace, also on a processor the catalog does not name.
#[test]
fn only_apple_downloads_the_q8f16_kokoro_weights() {
    for processor in ["aarch64", "x86_64", "riscv64"] {
        let catalog = Catalog::parse_for(EMBEDDED, processor).unwrap();
        let weights = &catalog.voice(crate::kokoro::MODEL_ID).unwrap().files[0];
        assert!(!weights.url.contains("q8f16"), "{processor}");
        assert_ne!(weights.bytes, 86_033_585, "{processor}");
        assert_eq!(
            weights
                .replaces
                .iter()
                .filter(|pin| pin.bytes == 86_033_585)
                .count(),
            1,
            "{processor}"
        );
    }
}

fn the_kokoro_pins(processor: &str, weights: &str, bytes: u64, sha256: &str) {
    let catalog = Catalog::parse_for(EMBEDDED, processor).unwrap();
    let entry = catalog.voice(crate::kokoro::MODEL_ID).unwrap();
    assert_eq!(entry.kind, ModelKind::Voice);
    let files: Vec<_> = entry.files.iter().map(|f| f.file.as_str()).collect();
    assert_eq!(files, crate::kokoro::FILES);
    let expect = [
        (bytes, sha256),
        (
            28_200_960,
            "1c5a5b983d3d50d8586d437a51f3faa2da7919ce76a013c081e65671a3447c29",
        ),
        (
            687,
            "6ebb6bb288f20f3ae8d004d3c2ca27697da27c037d75e81a60e2a6a663f95425",
        ),
    ];
    // The weights come from onnx-community (D-28); the voices and tokens from
    // sherpa-onnx's export, whose voices are the same floats as hexgrad's.
    let weights = format!(
        "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/\
        1939ad2a8e416c0acfeecc08a694d14ef25f2231/onnx/{weights}"
    );
    let repo = "https://huggingface.co/csukuangfj/kokoro-int8-multi-lang-v1_0/resolve/";
    assert_eq!(entry.files[0].url, weights);
    for (file, (bytes, sha)) in entry.files.iter().zip(expect) {
        assert_eq!(
            (file.bytes, file.sha256.as_str()),
            (bytes, sha),
            "{}",
            file.file
        );
        if file.url == weights {
            continue;
        }
        assert!(
            file.url
                .starts_with(&format!("{repo}57adb37fc0e8d4bd430cfc1b8f8c2294945b9af2/")),
            "{}",
            file.url
        );
        assert!(
            file.url.ends_with(&format!("/{}", file.file)),
            "{}",
            file.url
        );
    }
    assert_eq!(entry.bytes(), bytes + 28_201_647);
    assert!(entry.info.as_ref().unwrap().ram_peak_bytes < 1_500_000_000);
    assert_eq!(entry.license, "Apache-2.0");
    assert_eq!(entry.languages, Languages::English);
    assert!(entry.default);
}

#[test]
fn the_voice_models_are_listed_in_order_and_a_phone_gets_those_that_fit() {
    let ids = |entries: Vec<&ModelEntry>| -> Vec<String> {
        entries.into_iter().map(|entry| entry.id.clone()).collect()
    };
    let (kokoro, phonon) = (crate::kokoro::MODEL_ID, crate::phonon::MODEL_ID);
    let neutts = crate::neutts::MODEL_ID;
    let all = [kokoro, phonon, neutts];
    assert_eq!(ids(embedded().voice.iter().collect()), all);
    for entry in &embedded().voice {
        assert!(crate::tts_protocol::TtsEngine::of_model(&entry.id).is_some());
    }
    assert_eq!(ids(phone_voices(779_999_999)), [""; 0]);
    assert!(phone_voice_extras(779_999_999).is_empty());
    assert_eq!(ids(phone_voices(780_000_000)), [neutts]);
    assert_eq!(
        ids(phone_voice_extras(780_000_000))[..2],
        [crate::neutts::ENCODER_ID, crate::neutts::JAPANESE_ID]
    );
    assert_eq!(ids(phone_voices(900_000_000)), [phonon, neutts]);
    // An unknown memory counts as 2.1 GB, which is too little for Kokoro.
    assert_eq!(ids(phone_voices(0)), [phonon, neutts]);
    let minimum = match PROCESSOR {
        "x86_64" => 2_520_000_000,
        _ => 2_400_000_000,
    };
    assert_eq!(ids(phone_voices(minimum - 1)), [phonon, neutts]);
    assert_eq!(ids(phone_voices(minimum)), all);
    assert_eq!(ids(phone_voices(8_000_000_000)), all);
}

/// Sizes from the Hugging Face API and hashes from the `SHA256SUMS` of the same revision.
#[test]
fn neutts_and_its_parts_are_pinned_gated_and_share_a_folder() {
    let linux = Catalog::parse_for(EMBEDDED, "aarch64").unwrap();
    let engine = crate::neutts::NEURAL_ENGINE_ID;
    assert!(linux.voice_extra(engine).is_none(), "only Apple has one");
    let catalog = Catalog::parse_for(EMBEDDED, "apple").unwrap();
    let engine = catalog.voice_extra(engine).unwrap();
    let voice = catalog.voice(crate::neutts::MODEL_ID).unwrap();
    let encoder = catalog.voice_extra(crate::neutts::ENCODER_ID).unwrap();
    let japanese = catalog.voice_extra(crate::neutts::JAPANESE_ID).unwrap();
    let names = |entry: &ModelEntry| -> Vec<String> {
        entry.files.iter().map(|file| file.file.clone()).collect()
    };
    assert_eq!(
        names(voice),
        [crate::neutts::BACKBONE_FILE, crate::neutts::DECODER_FILE]
    );
    assert_eq!(names(encoder), [crate::neutts::ENCODER_FILE]);
    assert!(names(japanese).contains(&crate::neutts::JAPANESE_FILE.to_owned()));
    assert!(names(japanese).iter().all(|n| n.starts_with("japanese/")));
    assert_eq!(voice.bytes(), 78_536_544);
    assert_eq!(encoder.bytes(), 49_207_712);
    assert_eq!(japanese.bytes(), 107_304_813);
    assert_eq!(voice.license, "NeuTTS Open License 1.1");
    assert_eq!(encoder.license, "Apache-2.0");
    assert_eq!(japanese.license, "BSD-3-Clause");
    // Nine Core ML bundles of five files, whose names tell the library which model each is for.
    assert_eq!((engine.files.len(), engine.bytes()), (45, 122_090_909));
    for name in names(engine) {
        assert!(name.contains(".mlmodelc/"), "{name}");
        assert!(
            name.starts_with("neutts-backbone-q8_0.") || name.starts_with("neutts-decoder-q8_0.")
        );
    }
    for entry in [voice, encoder, japanese, engine] {
        assert_eq!(entry.voice_folder(), crate::neutts::MODEL_ID);
        for file in &entry.files {
            assert_eq!(
                file.url,
                format!(
                    "https://huggingface.co/neuphonic/neutts-mini-1/resolve/\
                     0d00c58515ae2063ef41a9781a64005a0bab6ed0/{}",
                    file.file
                )
            );
        }
    }
    let gated: Vec<_> = catalog.models().filter(|entry| entry.gated).collect();
    assert_eq!(gated, [voice, encoder, japanese, engine]);
}

/// Sizes and hashes from the downloaded files, the same as the Hugging Face API gives.
#[test]
fn the_phonon_model_is_pinned_and_stays_under_200_mb() {
    let entry = embedded().voice(crate::phonon::MODEL_ID).unwrap();
    assert_eq!(entry.license, "Apache-2.0");
    assert!(!entry.default);
    let model = [
        (
            crate::phonon::WEIGHTS_FILE,
            64_512_352,
            "a7d9aad2cd6dc66473f24a08bc6d2939030ef4d751ef82349361fbef3272dbae",
        ),
        (
            crate::phonon::CONFIG_FILE,
            4_634,
            "b5d0f88353638370d94035b7d73d7d6577c0554d78f8d7ecfd40490aae39ae85",
        ),
        (
            crate::phonon::TOKENIZER_FILE,
            277_967,
            "691a00068fa7b989f2f3e5ae5daa2d1a5bb319f2d5360deafcfb19a8bb6e7936",
        ),
    ];
    let (files, voices) = entry.files.split_at(model.len());
    for (file, (name, bytes, sha256)) in files.iter().zip(model) {
        assert_eq!(
            (file.file.as_str(), file.bytes, file.sha256.as_str()),
            (name, bytes, sha256)
        );
        assert_eq!(
            file.url,
            format!(
                "https://huggingface.co/gradium/phonon-31m-en/resolve/\
                 a924866d9e6e2ad91fc3c797d3ef28587f021026/{name}"
            )
        );
    }
    // Every voice of the menu has its file, in the same order.
    let names: Vec<_> = voices.iter().map(|file| file.file.clone()).collect();
    let menu: Vec<_> = crate::phonon::VOICES.iter().map(|v| v.file()).collect();
    assert_eq!(names, menu);
    let mut hashes: Vec<_> = voices.iter().map(|file| &file.sha256).collect();
    hashes.sort();
    hashes.dedup();
    assert_eq!(hashes.len(), voices.len(), "each voice has its own file");
    for file in voices {
        assert_eq!((file.bytes, file.sha256.len()), (256_136, 64));
        assert!(file.url.starts_with(PHONON_VOICES), "{}", file.url);
    }
    assert_eq!(entry.bytes(), 72_479_033);
}

const PHONON_VOICES: &str = "https://huggingface.co/gradium/phonon-voices/resolve/\
                             6eb682034a8b7ddf8b0cc14664975b93f1bcb403/voices/";

#[test]
fn a_voice_model_needs_its_kind_its_files_and_a_safe_folder() {
    let good = "a".repeat(64);
    let voice = |id: &str, kind: &str, files: Vec<Value>| {
        parse(
            json!({"whisper": [], "voice": [{"id": id, "kind": kind, "name": "N",
            "license": "MIT", "languages": "english", "files": files}]}),
        )
    };
    let file = |name: &str| json!({"file": name, "bytes": 5, "sha256": good, "url": "u"});
    let parsed = voice("v", "voice", vec![file("a.onnx")]).unwrap();
    assert_eq!(parsed.voice[0].bytes(), 5);
    assert!(voice("v", "speech", vec![file("a.onnx")]).is_err());
    assert!(voice("../v", "voice", vec![file("a.onnx")]).is_err());
    assert!(voice("v", "voice", vec![]).is_err());
    assert!(voice("v", "voice", vec![file("words/sys.dic")]).is_ok());
    for path in ["../a.onnx", "a/../../b", "/a", "a//b", "a/", "a\\b", "a/.b"] {
        assert!(voice("v", "voice", vec![file(path)]).is_err(), "{path}");
    }
    let single = |name: &str| {
        let mut item = file(name);
        item["id"] = json!("s");
        item["name"] = json!("S");
        item["license"] = json!("MIT");
        item["languages"] = json!("english");
        parse(json!({"whisper": [item]}))
    };
    assert!(single("a.bin").is_ok());
    assert!(single("a/b.bin").is_err(), "a speech model is one file");
    assert!(voice("v", "voice", vec![file("a.onnx"), file("a.onnx")]).is_err());
    let two = parse(json!({"whisper": [], "voice": [
        {"id": "a", "kind": "voice", "name": "A", "license": "MIT", "languages": "english",
            "files": [file("tokenizer.json")]},
        {"id": "b", "kind": "voice", "name": "B", "license": "MIT", "languages": "english",
            "files": [file("tokenizer.json")]},
    ]}));
    assert!(
        two.is_ok(),
        "two voice folders may hold a file of the same name"
    );
    let old = parse(json!({"whisper": []})).unwrap();
    assert!(
        old.voice.is_empty(),
        "a catalog from before voice models parses"
    );
}

#[test]
fn kokoro_replaces_the_first_weights_it_shipped_with() {
    let entry = embedded().voice(crate::kokoro::MODEL_ID).unwrap();
    let model = &entry.files[0];
    assert_eq!(model.file, "model.int8.onnx");
    let pin = model.old_pin_of_size(114_203_756).unwrap();
    assert_eq!(
        pin.sha256,
        "4b86207ef680e394d8343bee22dfc4c512e5c707c6d9578e3f35ab09bffd6b36"
    );
    // The all-int8 weights before the q8f16 ones.
    let pin = model.old_pin_of_size(114_202_993).unwrap();
    assert_eq!(
        pin.sha256,
        "75635ea3b85a32d00094dcdd61a258aba87c160f7c264c304a7b3ae9d734195e"
    );
    // Macs had the uint8 weights for a while (#274) and are back on the q8f16 ones (#190).
    let q8f16 = (
        86_033_585,
        "04c658aec1b6008857c2ad10f8c589d4180d0ec427e7e6118ceb487e215c3cd0",
    );
    let uint8 = (
        177_464_632,
        "6607a397d77b8514065420b7c1e7320117f7aabfdb45ce15f0050c5b0fe75aea",
    );
    for (processor, (bytes, sha256)) in [
        ("apple", uint8),
        ("aarch64", q8f16),
        ("x86_64", q8f16),
        ("x86_64", uint8),
    ] {
        let catalog = Catalog::parse_for(EMBEDDED, processor).unwrap();
        let entry = catalog.voice(crate::kokoro::MODEL_ID).unwrap();
        let pin = entry.files[0].old_pin_of_size(bytes);
        assert_eq!(
            pin.map(|pin| pin.sha256.as_str()),
            Some(sha256),
            "{processor} {bytes}"
        );
    }
    assert_eq!(model.old_pin_of_size(model.bytes), None);
    assert!(
        entry.files[1..].iter().all(|file| file.replaces.is_empty()),
        "only the changed file lists an old pin"
    );
}

/// A data folder can move between computers, and older versions gave every processor one file.
#[test]
fn the_kokoro_weights_of_one_processor_update_to_those_of_another() {
    let weights = |processor: &str| {
        let catalog = Catalog::parse_for(EMBEDDED, processor).unwrap();
        catalog.voice(crate::kokoro::MODEL_ID).unwrap().files[0].clone()
    };
    let all = ["apple", "aarch64", "x86_64"].map(weights);
    for here in &all {
        for there in all.iter().filter(|there| there.sha256 != here.sha256) {
            let pin = here.old_pin_of_size(there.bytes).unwrap();
            assert_eq!(pin.sha256, there.sha256);
        }
    }
}

#[test]
fn values_for_another_processor_change_nothing() {
    let mut entry = old_entry("x", &"a".repeat(64), "f");
    entry["processors"] = json!({"x86_64": {"name": "Wide"}});
    let json = json!({"whisper": [entry]}).to_string();
    let name = |processor| {
        Catalog::parse_for(&json, processor).unwrap().whisper[0]
            .name
            .clone()
    };
    assert_eq!(name("x86_64"), "Wide");
    assert_ne!(name("aarch64"), "Wide");
}

#[test]
fn a_file_lists_the_pins_it_replaces_and_never_its_own() {
    let old = json!({"bytes": 4, "sha256": "b".repeat(64)});
    let with = |replaces: Value| {
        let mut entry = old_entry("x", &"a".repeat(64), "f");
        entry["replaces"] = replaces;
        parse(json!({"whisper": [entry]}))
    };
    let catalog = with(json!([old])).unwrap();
    assert_eq!(catalog.whisper[0].files[0].replaces.len(), 1);
    assert!(with(json!([{"bytes": 4, "sha256": "short"}])).is_err());
    assert!(with(json!([{"sha256": "b".repeat(64)}])).is_err());
    assert!(
        with(json!([{"bytes": 9, "sha256": "a".repeat(64)}])).is_err(),
        "the current hash is not an old pin"
    );
    assert!(
        with(json!([{"bytes": 5, "sha256": "b".repeat(64)}])).is_err(),
        "the current size is not an old pin"
    );
}

#[test]
fn kirinki_corrects_plain_english_and_the_rest_goes_to_a_generative_model() {
    let general = Tuned::built_in(Profile::General);
    let email = Tuned::built_in(Profile::Email);
    let mut custom = general.clone();
    custom.prompt = "Make it formal.".to_owned();
    let all = |_: &str| true;
    let without_qwen = |id: &str| id != LLM_GENERAL;
    let only_edit = |id: &str| id == LLM_EDIT;

    assert_eq!(correction_model(&general, "en", all), Some(LLM_EDIT));
    assert_eq!(correction_model(&email, "en", all), Some(LLM_CLEANUP));
    assert_eq!(correction_model(&email, "en", only_edit), None);
    for language in ["de", ""] {
        assert_eq!(correction_model(&general, language, all), Some(LLM_GENERAL));
        assert_eq!(correction_model(&general, language, without_qwen), None);
    }
    assert_eq!(correction_model(&custom, "en", all), Some(LLM_GENERAL));
    assert_eq!(correction_model(&custom, "en", without_qwen), None);
    // S1-mini follows a changed style, so a style alone never leaves the cleanup without a model.
    let mut casual = general.clone();
    casual.controls.styling = crate::llm_prompt::Styling::Casual;
    assert_eq!(correction_model(&casual, "en", all), Some(LLM_CLEANUP));
    assert_eq!(correction_model(&casual, "en", only_edit), None);
    assert_eq!(correction_model(&casual, "de", without_qwen), None);
    assert_eq!(
        correction_model(&Tuned::selection(), "en", all),
        Some(LLM_CLEANUP)
    );
    assert_eq!(correction_model(&Tuned::selection(), "en", only_edit), None);
}
