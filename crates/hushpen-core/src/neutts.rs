//! NeuTTS Mini 1 by Neuphonic: a small voice model for nine languages that can also speak in a
//! voice made from a short recording.
//!
//! The model files sit behind terms on Hugging Face (`gated` in the catalog), so a download needs
//! the user's own access token. The library that runs them is pinned to [`VERSION`]. Parts that
//! only some people need are models of their own in the catalog ([`ENCODER_ID`], [`JAPANESE_ID`],
//! [`NEURAL_ENGINE_ID`]), and their files go into this model's folder, where the library looks for
//! them.

use serde_json::Value;

pub const MODEL_ID: &str = "neutts-mini-1-q8_0";
/// The voice encoder. Only making a voice from a recording needs it.
pub const ENCODER_ID: &str = "neutts-voice-encoder-q8_0";
/// The dictionary that turns Japanese writing into sounds.
pub const JAPANESE_ID: &str = "neutts-japanese";
/// The Core ML models for Apple's Neural Engine, only in the catalog of an Apple processor. The
/// library uses them by itself when they are beside the model files.
pub const NEURAL_ENGINE_ID: &str = "neutts-neural-engine";

pub const BACKBONE_FILE: &str = "neutts-backbone-q8_0.gguf";
pub const DECODER_FILE: &str = "neutts-decoder-q8_0.gguf";
pub const ENCODER_FILE: &str = "neutts-voice-encoder-q8_0.gguf";
/// The largest file of the Japanese dictionary, by which the library finds the others.
pub const JAPANESE_FILE: &str = "japanese/sys.dic";

/// Folders the worker writes into the model's folder: the library's word lists and the voices
/// that come with the app. They go when the model is deleted, as does all of its folder.
pub const WORKER_FOLDERS: [&str; 2] = ["data", "voices"];

/// The version of the library whose functions the worker knows.
pub const VERSION: &str = "2.0.1";

#[cfg(target_os = "macos")]
pub const LIBRARY: &str = "libneutts.dylib";
#[cfg(target_os = "windows")]
pub const LIBRARY: &str = "neutts.dll";
/// Beside the program of the iPhone app, which carries it as a framework.
#[cfg(target_os = "ios")]
pub const LIBRARY: &str = "Frameworks/NeuTTS.framework/NeuTTS";
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "ios")))]
pub const LIBRARY: &str = "libneutts.so";

pub const SAMPLE_RATE: u32 = 24_000;
pub const DEFAULT_VOICE: &str = "amelia";

/// The languages the model speaks, in the order of the voice menu.
pub const LANGUAGES: [&str; 9] = ["en", "fr", "de", "es", "pt", "it", "ko", "zh", "ja"];

/// The length of a recording a voice can be made from. Five to eight seconds sound best.
pub const MIN_CLIP_SECS: f32 = 1.0;
pub const MAX_CLIP_SECS: f32 = 8.0;

/// One voice that comes with the app. The worker holds its file and its transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NeuTtsVoice {
    /// The name in lower case. No voice of another model has the same id.
    pub id: &'static str,
    pub name: &'static str,
    /// The language and the voice, for a menu that groups the voices: `French, female`.
    pub group: &'static str,
    /// The code of the language it was recorded in and reads.
    pub language: &'static str,
}

const fn voice(
    id: &'static str,
    name: &'static str,
    group: &'static str,
    language: &'static str,
) -> NeuTtsVoice {
    NeuTtsVoice {
        id,
        name,
        group,
        language,
    }
}

pub const VOICES: [NeuTtsVoice; 22] = [
    voice("amelia", "Amelia", "English, female", "en"),
    voice("oscar", "Oscar", "English, male", "en"),
    voice("camille", "Camille", "French, female", "fr"),
    voice("chloe", "Chloe", "French, female", "fr"),
    voice("louis", "Louis", "French, male", "fr"),
    voice("lena", "Lena", "German, female", "de"),
    voice("jonas", "Jonas", "German, male", "de"),
    voice("felix", "Felix", "German, male", "de"),
    voice("lucia", "Lucia", "Spanish, female", "es"),
    voice("carmen", "Carmen", "Spanish, female", "es"),
    voice("diego", "Diego", "Spanish, male", "es"),
    voice("beatriz", "Beatriz", "Portuguese, female", "pt"),
    voice("rafael", "Rafael", "Portuguese, male", "pt"),
    voice("giulia", "Giulia", "Italian, female", "it"),
    voice("marco", "Marco", "Italian, male", "it"),
    voice("minji", "Minji", "Korean, female", "ko"),
    voice("junho", "Junho", "Korean, male", "ko"),
    voice("mei", "Mei", "Chinese, female", "zh"),
    voice("wei", "Wei", "Chinese, male", "zh"),
    voice("hao", "Hao", "Chinese, male", "zh"),
    voice("haruka", "Haruka", "Japanese, female", "ja"),
    voice("kenji", "Kenji", "Japanese, male", "ja"),
];

pub fn find_voice(id: &str) -> Option<&'static NeuTtsVoice> {
    VOICES.iter().find(|voice| voice.id == id)
}

/// What Preview reads with a voice of `language`: a voice reads every text as its own language.
pub fn sample(language: &str) -> &'static str {
    match language {
        "fr" => "Bonjour\u{a0}! Voici comment Hushpen lit votre texte à voix haute.",
        "de" => "Hallo! So liest Hushpen deinen Text vor.",
        "es" => "¡Hola! Así lee Hushpen tu texto en voz alta.",
        "pt" => "Olá! É assim que o Hushpen lê o seu texto em voz alta.",
        "it" => "Ciao! Ecco come Hushpen legge il tuo testo ad alta voce.",
        "ko" => "안녕하세요! 허시펜은 이렇게 글을 읽어 드립니다.",
        "zh" => "你好！这就是我为你朗读文字的声音。",
        "ja" => "こんにちは。このように文章を読み上げます。",
        _ => "Hello! This is how Hushpen reads your text aloud.",
    }
}

/// The files of a voice made from a recording, in a folder of its own on this device. To speak
/// with it, `Speak` takes the absolute path of that folder in place of a voice id.
pub const CLIP_FILE: &str = "reference.wav";
pub const VOICE_FILE: &str = "voice.mtv";
pub const INFO_FILE: &str = "voice.json";

/// What the library must know about a recording: the words in it and their language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub transcript: String,
    pub language: String,
}

impl Reference {
    /// The words with their line breaks and extra spaces removed, or why they cannot be used.
    pub fn new(transcript: &str, language: &str) -> Result<Self, &'static str> {
        let transcript = transcript.split_whitespace().collect::<Vec<_>>().join(" ");
        if transcript.is_empty() {
            return Err("Type the words you say in the recording.");
        }
        if !LANGUAGES.contains(&language) {
            return Err("NeuTTS does not speak this language.");
        }
        Ok(Self {
            transcript,
            language: language.to_owned(),
        })
    }

    /// From the [`INFO_FILE`] of a voice.
    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str);
        Self::new(text("transcript")?, text("language")?).ok()
    }
}

/// What the library noticed about a new voice. The bits are the library's own.
const WARNINGS: [(u32, &str); 8] = [
    (
        1 << 4,
        "The words you typed do not seem to match the recording. Check them.",
    ),
    (
        1 << 0,
        "The recording is short. With 5 to 8 seconds the voice sounds closer to the real one.",
    ),
    (
        1 << 5,
        "The recording has background noise, and the voice will have it too.",
    ),
    (
        1 << 7,
        "The recording has a lot of echo, and the voice will have it too.",
    ),
    (
        1 << 6,
        "The recording sounds like a phone call, and the voice will too.",
    ),
    (
        1 << 2,
        "There may be a sound before the first word or after the last one.",
    ),
    (
        1 << 1,
        "The recording is long, so reading aloud starts later.",
    ),
    (1 << 3, "Some words may come at the wrong time."),
];

/// The most useful of the library's warnings about a new voice, in words.
pub fn warning(bits: u32) -> Option<&'static str> {
    WARNINGS
        .iter()
        .find(|(bit, _)| bits & bit != 0)
        .map(|(_, text)| *text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn voice_ids_are_unique_across_the_models_and_every_language_has_one() {
        for (index, voice) in VOICES.iter().enumerate() {
            assert!(VOICES[..index].iter().all(|other| other.id != voice.id));
            assert!(crate::kokoro::find_voice(voice.id).is_none());
            assert!(crate::phonon::find_voice(voice.id).is_none());
            assert_eq!(voice.id, voice.name.to_lowercase());
            let name = crate::language::name(voice.language).unwrap();
            assert_eq!(voice.group.split(',').next(), Some(name));
        }
        for language in LANGUAGES {
            assert!(VOICES.iter().any(|voice| voice.language == language));
        }
        assert_eq!(find_voice(DEFAULT_VOICE).unwrap().language, "en");
    }

    #[test]
    fn a_reference_needs_words_and_a_language_the_model_speaks() {
        let reference = Reference::new("  One\n two ", "en").unwrap();
        assert_eq!(reference.transcript, "One two");
        assert!(Reference::new(" \n", "en").is_err());
        assert!(Reference::new("Ett två", "sv").is_err());
        let json = json!({"transcript": "One two", "language": "en", "name": "Me"});
        assert_eq!(Reference::from_json(&json), Some(reference));
        assert_eq!(Reference::from_json(&json!({"language": "en"})), None);
    }

    #[test]
    fn a_wrong_transcript_is_named_before_any_other_warning() {
        assert_eq!(warning(0), None);
        assert!(warning(0b1_0001).unwrap().contains("words you typed"));
        assert!(warning(1).unwrap().contains("short"));
        for bit in 0..8 {
            assert!(warning(1 << bit).is_some(), "{bit}");
        }
    }
}
