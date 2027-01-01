//! `cargo xtask licenses`: writes `assets/THIRD-PARTY-NOTICES.html`, the page every package ships
//! and the About row opens. Parts: the sections for code, fonts, and models that cargo-about
//! cannot see (texts under `packaging/licenses/manual/`), then the cargo-about listing of every
//! crate. cargo-about runs offline, so the page depends on the lock file and the local crate
//! sources only.

use std::fs;
use std::path::Path;
use std::process::Command;

const ABOUT_CONFIG: &str = "packaging/licenses/about.toml";
const ABOUT_TEMPLATE: &str = "packaging/licenses/about.hbs";
const OUTPUT: &str = "assets/THIRD-PARTY-NOTICES.html";

pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    /// Plain text under the heading: who made it, the license name, where it is used.
    pub note: &'static str,
    /// License texts, relative to the repo root.
    pub texts: &'static [&'static str],
}

const MIT_GGML: &str = "packaging/licenses/manual/mit-ggml.txt";
const APACHE: &str = "packaging/licenses/manual/apache-2.0.txt";

pub const SECTIONS: &[Section] = &[
    Section {
        id: "whisper-cpp",
        title: "whisper.cpp",
        note: "Speech recognition engine, built into Hushpen. MIT license. https://github.com/ggml-org/whisper.cpp",
        texts: &[MIT_GGML],
    },
    Section {
        id: "llama-cpp",
        title: "llama.cpp",
        note: "Text cleanup engine, built into the hushpen-llm worker. MIT license. https://github.com/ggml-org/llama.cpp",
        texts: &[MIT_GGML],
    },
    Section {
        id: "ggml",
        title: "ggml",
        note: "Tensor library inside whisper.cpp and llama.cpp. MIT license. https://github.com/ggml-org/ggml",
        texts: &[MIT_GGML],
    },
    Section {
        id: "jna",
        title: "Java Native Access and libffi",
        note: "Android native bridge, Java Native Access 5.18.1 (https://github.com/java-native-access/jna), used under the Apache License 2.0 printed below. Its native library statically includes libffi under the following MIT license.",
        texts: &["packaging/licenses/manual/mit-libffi.txt"],
    },
    Section {
        id: "sherpa-onnx",
        title: "sherpa-onnx",
        note: "Speech toolkit the hushpen-tts voice worker loads as a shared library (the k2-fsa project, https://github.com/k2-fsa/sherpa-onnx). Apache License 2.0. The library statically contains kaldi-native-fbank, kaldifst, OpenFst, and simple-sentencepiece (Apache License 2.0), nlohmann/json (MIT), fastcluster (BSD-2-Clause), kissfft (BSD-3-Clause), and utf8proc (MIT); their texts follow.",
        texts: &[
            APACHE,
            "packaging/licenses/manual/mit-nlohmann-json.txt",
            "packaging/licenses/manual/bsd-fastcluster.txt",
            "packaging/licenses/manual/bsd-kissfft.txt",
            "packaging/licenses/manual/utf8proc.txt",
        ],
    },
    Section {
        id: "onnxruntime",
        title: "ONNX Runtime",
        note: "Model runtime the hushpen-tts voice worker loads for sherpa-onnx (Microsoft, https://github.com/microsoft/onnxruntime, version 1.28.2). MIT license. The third-party notices of the library follow its own license.",
        texts: &[
            "packaging/licenses/manual/mit-onnxruntime.txt",
            "packaging/licenses/manual/onnxruntime-notices.txt",
        ],
    },
    Section {
        id: "permissionflow",
        title: "PermissionFlow",
        note: "The floating guide beside System Settings on macOS follows the drag panel of PermissionFlow (https://github.com/jaywcjlove/PermissionFlow), rewritten in Rust. MIT license.",
        texts: &["packaging/licenses/manual/mit-permissionflow.txt"],
    },
    Section {
        id: "gpui",
        title: "GPUI",
        note: "User interface framework (the gpui-pre crates), Copyright 2022 - 2025 Zed Industries, Inc. Apache License 2.0. https://github.com/zed-industries/zed",
        texts: &[APACHE],
    },
    Section {
        id: "gpui-kit",
        title: "GPUI Kit",
        note: "User interface components (the gpui-kit crates). Apache License 2.0. https://github.com/longbridge/gpui-kit",
        texts: &[APACHE],
    },
    Section {
        id: "symphonia",
        title: "symphonia",
        note: "Audio file decoding (the symphonia crates), used unmodified. Mozilla Public License 2.0. The source is at https://github.com/pdeljanov/Symphonia and on crates.io under the versions in the crate list below.",
        texts: &["packaging/licenses/manual/mpl-2.0.txt"],
    },
    Section {
        id: "sqlite",
        title: "SQLite",
        note: "Database for the history and the dictionary, compiled into Hushpen through rusqlite. Public domain.",
        texts: &["packaging/licenses/manual/sqlite.txt"],
    },
    Section {
        id: "inter",
        title: "Inter",
        note: "The font Hushpen shows on Linux and in the Android app, and embeds in every desktop build, Copyright (c) 2016 The Inter Project Authors. SIL Open Font License 1.1. https://github.com/rsms/inter",
        texts: &["assets/fonts/OFL.txt"],
    },
    Section {
        id: "framework7-icons",
        title: "Framework7 Icons",
        note: "Icons of the Android app and keyboard, version 5.0.5. MIT license. https://github.com/framework7io/framework7-icons",
        texts: &["packaging/licenses/manual/mit-framework7-icons.txt"],
    },
    Section {
        id: "material-symbols",
        title: "Material Symbols",
        note: "Icons of the emoji groups in the Android keyboard, by Google. Apache License 2.0. https://github.com/google/material-design-icons",
        texts: &[APACHE],
    },
    Section {
        id: "unicode-emoji",
        title: "Unicode emoji data",
        note: "The emoji list and its search words in the Android keyboard, from emoji-test.txt (https://unicode.org/Public/emoji/latest/) and the Common Locale Data Repository (https://github.com/unicode-org/cldr). Unicode License V3.",
        texts: &["packaging/licenses/manual/unicode-v3.txt"],
    },
    Section {
        id: "whisper-models",
        title: "Whisper models",
        note: "The Whisper speech models Hushpen downloads on request: Large v3 Turbo Q5_0, Small Q5_1, and Base Q5_1, converted by ggml-org (https://huggingface.co/ggerganov/whisper.cpp). OpenAI Whisper, MIT license.",
        texts: &["packaging/licenses/manual/mit-openai-whisper.txt"],
    },
    Section {
        id: "parakeet-model",
        title: "Parakeet speech model",
        note: "NVIDIA Parakeet TDT 0.6B v3 (https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), Copyright NVIDIA Corporation. Creative Commons Attribution 4.0 International (https://creativecommons.org/licenses/by/4.0/). Hushpen downloads the Q4_K quantized conversion by ggml-org from https://huggingface.co/ggml-org/parakeet-GGUF on request. The conversion changes the weight format and precision. Hushpen also downloads mudler's Q8_0 conversion of NVIDIA Parakeet TDT-CTC 110M (https://huggingface.co/nvidia/parakeet-tdt_ctc-110m), same copyright and license, from https://huggingface.co/mudler/parakeet-cpp-gguf on request. It runs in parakeet.cpp, whose license is under the Nemotron Labs Unified section. NVIDIA does not endorse Hushpen.",
        texts: &["packaging/licenses/manual/cc-by-4.0.txt"],
    },
    Section {
        id: "nemotron-unified",
        title: "Nemotron Labs Unified speech model",
        note: "Hushpen downloads mudler's Q8_0 conversion of NVIDIA Nemotron Labs Unified ASR 0.6B on request. It runs in parakeet.cpp (https://github.com/mudler/parakeet.cpp). The runtime license, converter's notice, and model license follow.",
        texts: &[
            "vendor/whisper-rs-sys/whisper.cpp/src/unified/LICENSE",
            "packaging/licenses/manual/nemotron-unified.txt",
        ],
    },
    Section {
        id: "cohere-transcribe",
        title: "Cohere Transcribe 2 speech models",
        note: "Hushpen downloads cstr's GGUF conversions of Cohere Transcribe 2 and Cohere Transcribe 2 Nano by Cohere Labs (https://huggingface.co/CohereLabs/cohere-transcribe-2.0) on request. The models are published under the Apache License 2.0. They run in the Cohere runtime of CrispASR by CrispStrobe (https://github.com/CrispStrobe/CrispASR), MIT license. On supported Macs, Nano runs in CohereMetal by Bradley Farquharson (https://github.com/BradleyFarquharson/cohere-metal), MIT license. The Nano configuration and tokenizers are from Cohere Labs (https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano), Apache License 2.0.",
        texts: &[
            "vendor/whisper-rs-sys/whisper.cpp/src/cohere/LICENSE",
            APACHE,
            "vendor/cohere_metal/LICENSE",
        ],
    },
    Section {
        id: "tinyasr",
        title: "TinyASR speech models",
        note: "Hushpen downloads the TinyASR speech models by Telegram (https://huggingface.co/TelegramMessenger/TinyASR) on request. They run in tinyasr by dkaraush (https://github.com/dkaraush/tinyasr), which is built into Hushpen with its language detection model. The runtime and the models are published under the Apache License 2.0. The ONNX file of Silero VAD that the runtime reads is also built in; its license is under the Silero VAD section.",
        texts: &["vendor/tinyasr/LICENSE"],
    },
    Section {
        id: "speaker-labels",
        title: "Speaker labels of the iPhone and iPad app",
        note: "FluidAudio 0.18.8 by Fluid Inference (https://github.com/FluidInference/FluidAudio), Apache License 2.0, built into the app. It contains VBx by the Speech@FIT group of Brno University of Technology (Apache License 2.0) and fastcluster (BSD-2-Clause). On request the app downloads pyannote speaker-diarization-community-1 (https://huggingface.co/pyannote/speaker-diarization-community-1) by pyannote, with a speaker embedding model by WeSpeaker and PLDA parameters by BUT Speech@FIT. Creative Commons Attribution 4.0 International (https://creativecommons.org/licenses/by/4.0/). Fluid Inference changed the files: it converted them to Core ML (https://huggingface.co/FluidInference/speaker-diarization-coreml). None of them endorses Hushpen.",
        texts: &[
            APACHE,
            "packaging/licenses/manual/bsd-fastcluster.txt",
            "packaging/licenses/manual/cc-by-4.0.txt",
        ],
    },
    Section {
        id: "silero-vad",
        title: "Silero VAD",
        note: "Voice activity detector, bundled for dictation and file transcription. Silero Team, MIT license. Model v5.1.2, converted by ggml-org: https://huggingface.co/ggml-org/whisper-vad (revision 9ffd54a1e1ee413ddf265af9913beaf518d1639b). https://github.com/snakers4/silero-vad",
        texts: &["packaging/licenses/manual/mit-silero-vad.txt"],
    },
    Section {
        id: "llm-models",
        title: "LLM models",
        note: "The cleanup models Hushpen downloads on request: S1-mini by Superwhisper (a fine-tune of Qwen3-0.6B by the Alibaba Cloud Qwen team, from https://huggingface.co/superwhisper/s1-mini-GGUF) and Qwen3.5 2B (Alibaba Cloud Qwen team, from https://huggingface.co/unsloth/Qwen3.5-2B-GGUF). Both are published under the Apache License 2.0. S1-mini adds one term: any use, distribution, or integration of the model must identify it by its original name, \"S1-mini\" by \"Superwhisper\". The built-in English classifier uses statistical weights trained on sentences by Tatoeba contributors (https://tatoeba.org/en/downloads, CC BY 2.0 FR, https://creativecommons.org/licenses/by/2.0/fr/).",
        texts: &[APACHE],
    },
    Section {
        id: "kirinki-edit",
        title: "Kirinki Edit 14M",
        note: "The cleanup model for English that Hushpen downloads on request: Kirinki-Edit-14M, Copyright 2026 Feanor Labs / Auri, from https://huggingface.co/FeanorLabs/Kirinki-110M (pytorch_edit). It is fine-tuned from ELECTRA-Small-Discriminator by Google (https://huggingface.co/google/electra-small-discriminator). The word list of ELECTRA is built into Hushpen without changes. Both are published under the Apache License 2.0.",
        texts: &[APACHE],
    },
    Section {
        id: "kokoro-model",
        title: "Kokoro voice model",
        note: "The voice model Hushpen downloads on request for Read aloud: Kokoro 82M by hexgrad: the int8 and float16 weights from https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX, the voices and tokens from https://huggingface.co/csukuangfj/kokoro-int8-multi-lang-v1_0. Apache License 2.0.",
        texts: &[APACHE],
    },
    Section {
        id: "phonon-model",
        title: "Phonon voice model",
        note: "The smaller voice model Hushpen downloads on request for Read aloud: Phonon 31M English by Gradium, from https://huggingface.co/gradium/phonon-31m-en, and its voices from https://huggingface.co/gradium/phonon-voices. Apache License 2.0.",
        texts: &[APACHE],
    },
    Section {
        id: "neutts",
        title: "NeuTTS",
        note: "The NeuTTS 2.0.1 library, which the hushpen-tts voice worker and the phone apps load, its Chinese word data and its 22 voices, and the NeuTTS Mini 1 voice model Hushpen downloads on request for Read aloud, by Neuphonic Limited (https://github.com/neuphonic/neutts, https://huggingface.co/neuphonic/neutts-mini-1). NeuTTS Open License 1.1: commercial use by anyone with an annual revenue of 1 million US dollars or more needs a paid license from Neuphonic. Hushpen builds the phone libraries without the usage reports, and changed one file for it: PrivacyInfo.xcprivacy in the iPhone and iPad framework no longer lists collected data. 20 voices are short excerpts of recordings in FLEURS by Google (https://huggingface.co/datasets/google/fleurs), Creative Commons Attribution 4.0 International (https://creativecommons.org/licenses/by/4.0/), encoded by the model, some of them cleaned first. Their transcripts are sentences from FLoRes by Meta (https://github.com/facebookresearch/flores), Creative Commons Attribution-ShareAlike 4.0 International (https://creativecommons.org/licenses/by-sa/4.0/). The voices amelia and oscar are from Mozilla Common Voice, CC0 1.0. The decoder and the backbone of the model contain parts of Qwen3-TTS, Copyright 2026 Alibaba Cloud, Apache License 2.0. The licenses of NeuTTS and of the software inside the library follow.",
        texts: &[
            "packaging/licenses/manual/neutts_open_license_1.1.txt",
            "packaging/licenses/manual/neutts_runtime_licenses.txt",
            APACHE,
        ],
    },
    Section {
        id: "neutts-voice-encoder",
        title: "NeuTTS Voice Encoder",
        note: "The model Hushpen downloads on request to make a voice from a recording: the encoder of Qwen3-TTS-Tokenizer-12Hz (https://huggingface.co/Qwen/Qwen3-TTS-Tokenizer-12Hz), Copyright 2026 Alibaba Cloud, converted and quantized to 8 bits by Neuphonic (https://huggingface.co/neuphonic/neutts-mini-1). Apache License 2.0.",
        texts: &[APACHE],
    },
    Section {
        id: "open-jtalk-dictionary",
        title: "Open JTalk dictionary",
        note: "The Japanese dictionary Hushpen downloads on request for NeuTTS: the dictionary of Open JTalk 1.11 (https://open-jtalk.sourceforge.net), made from the NAIST Japanese Dictionary and UniDic, unchanged. BSD-3-Clause license.",
        texts: &["packaging/licenses/manual/bsd_open_jtalk_dictionary.txt"],
    },
    Section {
        id: "speaker-models",
        title: "Speaker label model",
        note: "The model Hushpen downloads on request to tell the voices of a meeting apart: Nemotron 3 Diarization by NVIDIA (https://huggingface.co/nvidia/Nemotron-3-Diarization), OpenMDW License Agreement 1.1, in the Q8_0 conversion by handy-computer. It runs in transcribe.cpp (https://github.com/handy-computer/transcribe.cpp), MIT license, which Hushpen ships with its own copy of ggml. The runtime license, the converter's notice, and the model license follow.",
        texts: &[
            "packaging/licenses/manual/mit-transcribe-cpp.txt",
            "packaging/licenses/manual/nemotron-3-diarization.txt",
        ],
    },
    Section {
        id: "misaki",
        title: "misaki",
        note: "English text-to-phoneme rules the hushpen-tts voice worker ports to Rust, and the American and British pronunciation lexicons it bundles (us_gold, us_silver, gb_gold, gb_silver): misaki 0.9.4 by hexgrad, https://github.com/hexgrad/misaki. Apache License 2.0.",
        texts: &[APACHE],
    },
    Section {
        id: "pos-tagger",
        title: "Part-of-speech tagger",
        note: "The word-class tagger that picks how Read aloud says words such as read, live, and record, built into the hushpen-tts worker. Hushpen trained its weights on public-domain Project Gutenberg books tagged by spaCy en_core_web_sm 3.8.0 (ExplosionAI GmbH, https://github.com/explosion/spacy-models), MIT license.",
        texts: &["packaging/licenses/manual/mit-spacy-en-core-web-sm.txt"],
    },
    Section {
        id: "g2p-model",
        title: "Unknown-word pronunciation model",
        note: "The model that gives Read aloud the sounds of words no word list has, such as names, built into the hushpen-tts worker. Hushpen trained it on two word lists: misaki's US gold and silver lexicons by hexgrad (https://github.com/hexgrad/misaki), Apache License 2.0, and the Carnegie Mellon Pronouncing Dictionary (https://github.com/cmusphinx/cmudict), whose license follows.",
        texts: &[APACHE, "packaging/licenses/manual/bsd-cmudict.txt"],
    },
];

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn section_html(section: &Section, texts: &[String]) -> String {
    let mut html = format!(
        "<section class=\"manual\" id=\"{}\">\n<h3>{}</h3>\n<p>{}</p>\n",
        section.id,
        escape(section.title),
        escape(section.note),
    );
    for text in texts {
        html.push_str(&format!("<pre>{}</pre>\n", escape(text.trim_end())));
    }
    html.push_str("</section>\n");
    html
}

/// The whole page. `about` is the cargo-about fragment; `texts[i]` belongs to `SECTIONS[i]`.
pub fn assemble(about: &str, texts: &[Vec<String>]) -> String {
    let mut html = String::from(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>Hushpen third-party notices</title>\n\
         <style>\n\
         :root { color-scheme: light dark; }\n\
         body { font: 14px/1.5 system-ui, sans-serif; max-width: 900px; margin: 24px auto; padding: 0 16px; }\n\
         pre { white-space: pre-wrap; font: 12px/1.4 ui-monospace, monospace; }\n\
         section { margin-bottom: 24px; }\n\
         </style>\n</head>\n<body>\n\
         <h1>Hushpen third-party notices</h1>\n\
         <p>Hushpen is free software under the GNU Affero General Public License, version 3 or \
         later. The source is at https://github.com/surajmandalcell/hushpen. Hushpen builds on \
         the software below. Each part keeps its own license.</p>\n\
         <h2>Libraries, fonts, and models</h2>\n",
    );
    for (section, section_texts) in SECTIONS.iter().zip(texts) {
        html.push_str(&section_html(section, section_texts));
    }
    html.push_str("<h2>Rust crates</h2>\n");
    html.push_str(about);
    html.push_str("\n</body>\n</html>\n");
    html
}

fn read_texts(root: &Path) -> Result<Vec<Vec<String>>, String> {
    SECTIONS
        .iter()
        .map(|section| {
            section
                .texts
                .iter()
                .map(|path| {
                    fs::read_to_string(root.join(path))
                        .map_err(|e| format!("cannot read {path} for {}: {e}", section.title))
                })
                .collect()
        })
        .collect()
}

fn cargo_about(root: &Path) -> Result<String, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = Command::new(cargo)
        .current_dir(root)
        .args(["about", "generate", "--locked", "--offline", "--workspace", "-c"])
        .arg(ABOUT_CONFIG)
        .arg(ABOUT_TEMPLATE)
        .output()
        .map_err(|e| {
            format!(
                "cannot start cargo about: {e}; install it with: cargo install --locked cargo-about --features cli"
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "cargo about failed ({}):\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| format!("cargo about wrote invalid UTF-8: {e}"))
}

pub fn run(root: &Path) -> Result<(), String> {
    let texts = read_texts(root)?;
    let about = cargo_about(root)?;
    let page = assemble(&about, &texts);
    let out = root.join(OUTPUT);
    fs::write(&out, &page).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    println!("licenses: wrote {} ({} bytes)", out.display(), page.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn repo() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
    }

    #[test]
    fn escape_covers_the_html_specials() {
        assert_eq!(escape("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
    }

    #[test]
    fn section_ids_are_unique() {
        let ids: BTreeSet<_> = SECTIONS.iter().map(|s| s.id).collect();
        assert_eq!(ids.len(), SECTIONS.len());
        assert_eq!(SECTIONS.len(), 33);
        assert!(ids.contains("tinyasr"));
        assert!(ids.contains("kirinki-edit"));
        assert!(ids.contains("g2p-model"));
        assert!(ids.contains("permissionflow"));
    }

    #[test]
    fn every_section_text_exists_and_is_not_empty() {
        let texts = read_texts(repo()).unwrap();
        for (section, section_texts) in SECTIONS.iter().zip(&texts) {
            assert!(!section_texts.is_empty(), "{} has no text", section.title);
            for text in section_texts {
                assert!(text.trim().len() > 100, "{} has a tiny text", section.title);
            }
        }
    }

    #[test]
    fn the_page_escapes_license_text_and_keeps_the_about_fragment() {
        let texts = vec![vec!["a < b & c".to_string()]; SECTIONS.len()];
        let page = assemble("<ul><li>crate 1.0</li></ul>", &texts);
        assert!(page.contains("<pre>a &lt; b &amp; c</pre>"));
        assert!(page.contains("<ul><li>crate 1.0</li></ul>"));
        for section in SECTIONS {
            assert!(page.contains(&format!("id=\"{}\"", section.id)));
        }
    }

    #[test]
    fn the_inter_section_reads_the_font_license_the_app_embeds() {
        let inter = SECTIONS.iter().find(|s| s.id == "inter").unwrap();
        assert_eq!(inter.texts, ["assets/fonts/OFL.txt"]);
    }
}
