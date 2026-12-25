//! The Phonon voice models by Gradium: small English voices for phones and computers.
//!
//! The runtime is the Rust crate `ptts`, so a phone needs no extra library. Only Phonon 31m is
//! offered. Its weights are public under Apache 2.0. The other Phonon models (4.5m, 6.8m, 13m,
//! and 40m) are CC BY-NC 4.0, and Hugging Face answers 401 for their files without an account
//! that accepted their terms, so the app cannot download them.

/// Phonon 31m with 8-bit weights. The 4-bit weights save 9 MB of the 72 MB download, need the
/// same memory, and took 1.7 times as long to speak on a 4-core ARM server.
pub const MODEL_ID: &str = "phonon-31m-en-q8";

pub const CONFIG_FILE: &str = "config.json";
pub const TOKENIZER_FILE: &str = "tokenizer.json";
pub const WEIGHTS_FILE: &str = "model.q8.gguf";

pub const SAMPLE_RATE: u32 = 24_000;
pub const DEFAULT_VOICE: &str = "easton";

/// One voice of `gradium/phonon-voices`. Its file is `<id>.safetensors` in the model's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhononVoice {
    /// The name in lower case. No Kokoro voice has the same id: those start with `af_` and so on.
    pub id: &'static str,
    pub name: &'static str,
    /// The accent and the voice, for a menu that groups the voices: `American, female`.
    pub group: &'static str,
}

impl PhononVoice {
    pub fn file(&self) -> String {
        format!("{}.safetensors", self.id)
    }

    pub fn language(&self) -> &'static str {
        if self.group.starts_with("British") {
            "en-GB"
        } else {
            "en-US"
        }
    }
}

const fn voice(id: &'static str, name: &'static str, group: &'static str) -> PhononVoice {
    PhononVoice { id, name, group }
}

const AF: &str = "American, female";
const AM: &str = "American, male";
const BF: &str = "British, female";
const BM: &str = "British, male";

/// The American and British catalogue voices, in the order of the voice list on Hugging Face.
pub const VOICES: [PhononVoice; 30] = [
    voice("zoey", "Zoey", AF),
    voice("juniper", "Juniper", AF),
    voice("everly", "Everly", AF),
    voice("harper", "Harper", AF),
    voice("hadley", "Hadley", AF),
    voice("delia", "Delia", AF),
    voice("marlowe", "Marlowe", AF),
    voice("brooklyn", "Brooklyn", AF),
    voice("easton", "Easton", AM),
    voice("micah", "Micah", AM),
    voice("trevor", "Trevor", AM),
    voice("russell", "Russell", AM),
    voice("preston", "Preston", AM),
    voice("miles", "Miles", AM),
    voice("sterling", "Sterling", AM),
    voice("maeve", "Maeve", BF),
    voice("freya", "Freya", BF),
    voice("pippa", "Pippa", BF),
    voice("elodie-rose", "Elodie-Rose", BF),
    voice("imogen", "Imogen", BF),
    voice("lottie", "Lottie", BF),
    voice("bryony", "Bryony", BF),
    voice("tilly", "Tilly", BF),
    voice("alfie", "Alfie", BM),
    voice("hugh", "Hugh", BM),
    voice("edwin", "Edwin", BM),
    voice("spencer", "Spencer", BM),
    voice("toby", "Toby", BM),
    voice("teddy", "Teddy", BM),
    voice("reuben", "Reuben", BM),
];

pub fn find_voice(id: &str) -> Option<&'static PhononVoice> {
    VOICES.iter().find(|voice| voice.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_ids_are_unique_and_never_a_kokoro_id() {
        for (index, voice) in VOICES.iter().enumerate() {
            assert!(VOICES[..index].iter().all(|other| other.id != voice.id));
            assert!(
                crate::kokoro::find_voice(voice.id).is_none(),
                "{}",
                voice.id
            );
            assert_eq!(voice.id, voice.name.to_lowercase());
        }
        let default = find_voice(DEFAULT_VOICE).unwrap();
        assert_eq!(
            (default.language(), default.file()),
            ("en-US", "easton.safetensors".into())
        );
        assert_eq!(find_voice("maeve").unwrap().language(), "en-GB");
    }
}
