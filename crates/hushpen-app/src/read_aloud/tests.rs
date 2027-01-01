use super::*;
use crate::storage;
use gpui_kit::{TestAppContext, VisualTestContext};
use hushpen_speech::{Pcm, VoiceQuality};
use hushpen_store::data_dir::DataDir;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Mutex;

/// A tenth of a second of sound for each chunk.
const CHUNK_SAMPLES: usize = SAMPLE_RATE as usize / 10;

struct FakeVoice {
    voices: Result<Vec<Voice>, SpeechError>,
    spoken: Mutex<Vec<(String, Option<String>, f32)>>,
    /// The code each chunk fails with, if any.
    fail: Mutex<Option<&'static str>>,
    /// When set, each chunk waits for a token first.
    gate: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl FakeVoice {
    fn new(voices: Result<Vec<Voice>, SpeechError>) -> Arc<Self> {
        Arc::new(Self {
            voices,
            spoken: Mutex::default(),
            fail: Mutex::default(),
            gate: Mutex::default(),
        })
    }

    /// Kokoro with its model, speaking every voice of [`VOICES`].
    fn kokoro() -> Arc<Self> {
        Self::new(Ok(VOICES
            .iter()
            .map(|voice| Voice {
                id: voice.id.into(),
                name: voice.name(),
                language: voice.language().into(),
                quality: VoiceQuality::Default,
            })
            .collect()))
    }

    fn spoken_voices(&self) -> Vec<Option<String>> {
        let spoken = self.spoken.lock().unwrap();
        spoken.iter().map(|(_, voice, _)| voice.clone()).collect()
    }
}

impl SpeechEngine for FakeVoice {
    fn available(&self) -> bool {
        self.voices.is_ok()
    }

    fn voices(&self) -> Result<Vec<Voice>, SpeechError> {
        self.voices.clone()
    }

    fn speak(&self, text: &str, voice: Option<&str>, speed: f32) -> Result<Pcm, SpeechError> {
        if let Some(gate) = &*self.gate.lock().unwrap() {
            let _ = gate.recv();
        }
        if let Some(code) = *self.fail.lock().unwrap() {
            return Err(SpeechError::new(code, "fake"));
        }
        self.spoken
            .lock()
            .unwrap()
            .push((text.to_owned(), voice.map(str::to_owned), speed));
        Ok(Pcm {
            rate: SAMPLE_RATE,
            samples: vec![0.1; CHUNK_SAMPLES],
        })
    }

    /// Like the real voices, it gives no sound at all for a part it cannot say: here one without
    /// English letters.
    fn speak_into(
        &self,
        text: &str,
        voice: Option<&str>,
        speed: f32,
        sink: &mut dyn FnMut(Pcm) -> bool,
    ) -> Result<(), SpeechError> {
        let pcm = self.speak(text, voice, speed)?;
        if text.chars().any(|c| c.is_ascii_alphanumeric()) {
            sink(pcm);
        }
        Ok(())
    }
}

type Work = Rc<RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

struct Fixture {
    read: Entity<ReadAloud>,
    storage: Rc<Storage>,
    kokoro: Arc<FakeVoice>,
    phonon: Arc<FakeVoice>,
    neutts: Arc<FakeVoice>,
    work: Work,
    folder: tempfile::TempDir,
}

fn open(cx: &mut TestAppContext) -> (Fixture, &mut VisualTestContext) {
    open_with(cx, FakeVoice::kokoro())
}

fn open_with(cx: &mut TestAppContext, kokoro: Arc<FakeVoice>) -> (Fixture, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let folder = tempfile::tempdir().unwrap();
    let storage =
        Rc::new(storage::open(DataDir::open(folder.path().join("data")).unwrap()).unwrap());
    let work: Work = Rc::default();
    let spawn: Spawner = {
        let work = Rc::clone(&work);
        Rc::new(move |job| {
            work.borrow_mut().push_back(job);
            Ok(())
        })
    };
    let window = cx.add_empty_window();
    let phonon = FakeVoice::new(Ok(Vec::new()));
    let english = |voice: &NeuTtsVoice| Voice {
        id: voice.id.into(),
        name: voice.name.into(),
        language: voice.language.into(),
        quality: VoiceQuality::Default,
    };
    // As without the Japanese add-on.
    let spoken = neutts::VOICES.iter().filter(|voice| voice.language != "ja");
    let neutts = FakeVoice::new(Ok(spoken.map(english).collect()));
    let parts = Parts {
        storage: Rc::clone(&storage),
        kokoro: Arc::clone(&kokoro) as Arc<dyn SpeechEngine>,
        phonon: Arc::clone(&phonon) as Arc<dyn SpeechEngine>,
        neutts: Arc::clone(&neutts) as Arc<dyn SpeechEngine>,
        spawn,
        silent: true,
    };
    let read = window.update(|window, cx| cx.new(|cx| ReadAloud::new(parts, window, cx)));
    let fixture = Fixture {
        read,
        storage,
        kokoro,
        phonon,
        neutts,
        work,
        folder,
    };
    run_all(window, &fixture);
    (fixture, window)
}

/// Kokoro without its downloaded model.
fn no_model() -> Arc<FakeVoice> {
    FakeVoice::new(Err(SpeechError::new(SPEECH_UNAVAILABLE, "no model")))
}

/// Runs every job that waits for a thread, then applies its events.
fn run_all(cx: &mut VisualTestContext, fixture: &Fixture) {
    cx.run_until_parked();
    loop {
        let job = fixture.work.borrow_mut().pop_front();
        let Some(job) = job else { break };
        job();
        cx.run_until_parked();
    }
}

fn state(cx: &mut VisualTestContext, fixture: &Fixture) -> Value {
    cx.update(|_, cx| fixture.read.read(cx).state_json(cx))
}

fn type_text(cx: &mut VisualTestContext, fixture: &Fixture, text: &str) {
    fixture
        .read
        .update(cx, |read, cx| read.set_text(text, TextFormat::Plain, cx));
}

#[gpui_kit::test]
fn every_kokoro_voice_is_listed_with_its_accent_and_heart_is_the_default(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let state = state(cx, &fixture);
    assert_eq!(state["voice"], DEFAULT_VOICE);
    assert_eq!(state["voice_name"], "Heart");
    assert_eq!(state["spoken_voice"], DEFAULT_VOICE);
    assert_eq!(state["blend"], json!([]));
    let voices = state["voices"].as_array().unwrap();
    assert_eq!(voices.len(), VOICES.len());
    let george = voices
        .iter()
        .find(|voice| voice["id"] == "bm_george")
        .unwrap();
    assert_eq!(
        (&george["name"], &george["group"]),
        (&json!("George"), &json!("British, male"))
    );
}

#[gpui_kit::test]
fn the_voice_blend_and_speed_are_kept_in_settings(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    fixture.read.update(cx, |read, cx| {
        read.set_voice("bf_emma", cx).unwrap();
        read.set_speed(1.23, cx).unwrap();
        assert!(read.set_voice("zf_xiaobei", cx).is_err());
        read.add_blend_voice(cx).unwrap();
        read.set_blend_voice(0, "am_adam", cx).unwrap();
        read.set_weight(Some(0), 32.0, cx).unwrap();
        read.set_weight(None, 68.0, cx).unwrap();
    });
    let settings = &fixture.storage.settings;
    assert_eq!(settings.get(VOICE_SETTING), Some(json!("bf_emma")));
    assert_eq!(settings.get(SPEED_SETTING), Some(json!(1.25)));
    assert_eq!(settings.get(BLEND_SETTING), Some(json!("am_adam:30")));
    assert_eq!(settings.get(WEIGHT_SETTING), Some(json!(70)));
    assert_eq!(state(cx, &fixture)["spoken_voice"], "bf_emma:70+am_adam:30");
}

#[gpui_kit::test]
fn phonon_reads_with_its_own_voice_and_kokoro_keeps_its_choice(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    fixture.read.update(cx, |read, cx| {
        read.set_voice("bf_emma", cx).unwrap();
        assert!(read.set_model("chatterbox", cx).is_err());
        read.set_model("phonon", cx).unwrap();
        assert!(read.set_voice("bf_emma", cx).is_err(), "not a Phonon voice");
    });
    let before = state(cx, &fixture);
    assert_eq!(before["model"], "phonon");
    assert_eq!(before["spoken_voice"], phonon::DEFAULT_VOICE);
    assert_eq!(
        before["voices"].as_array().unwrap().len(),
        phonon::VOICES.len()
    );

    run_all(cx, &fixture);
    type_text(cx, &fixture, "Hello there.");
    fixture.read.update(cx, |read, cx| {
        read.set_voice("juniper", cx).unwrap();
        read.play(cx).unwrap();
    });
    run_all(cx, &fixture);
    assert_eq!(fixture.phonon.spoken_voices(), [Some("juniper".to_owned())]);
    assert!(fixture.kokoro.spoken_voices().is_empty());
    let row = history::newest(&fixture.storage.database).unwrap().unwrap();
    assert_eq!(row.model_id.as_deref(), Some("phonon"));
    assert_eq!(row.source_name.as_deref(), Some("Juniper"));

    fixture
        .read
        .update(cx, |read, cx| read.set_model("kokoro", cx))
        .unwrap();
    assert_eq!(state(cx, &fixture)["spoken_voice"], "bf_emma");
}

#[gpui_kit::test]
fn a_voice_the_user_made_reads_first_in_the_menu_until_it_is_deleted(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    fixture
        .read
        .update(cx, |read, cx| read.set_model("neutts", cx))
        .unwrap();
    run_all(cx, &fixture);
    let stock = state(cx, &fixture);
    assert_eq!(stock["spoken_voice"], neutts::DEFAULT_VOICE);
    let voices = stock["voices"].as_array().unwrap();
    assert!(voices.iter().all(|voice| voice["id"] != "kenji"));

    let own = VoiceEntry {
        id: "v7".into(),
        name: "Zoé".into(),
        created_ms: 7,
        duration_ms: 6_000,
        reference: neutts::Reference::new("Bonjour à tous.", "fr").unwrap(),
    };
    fixture.read.update(cx, |read, cx| {
        read.set_model("kokoro", cx).unwrap();
        read.set_own_voices(vec![own], cx);
        assert!(read.use_own("v8", cx).is_err());
        read.use_own("v7", cx).unwrap();
    });
    run_all(cx, &fixture);
    let made = state(cx, &fixture);
    assert_eq!(
        (&made["model"], &made["voice"]),
        (&json!("neutts"), &json!("v7"))
    );
    assert_eq!(made["voices"][0]["group"], "French, cloned");
    fixture
        .read
        .update(cx, |read, cx| read.preview(cx))
        .unwrap();
    run_all(cx, &fixture);
    type_text(cx, &fixture, "Salut.");
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, &fixture);
    let texts: Vec<String> = {
        let spoken = fixture.neutts.spoken.lock().unwrap();
        assert!(spoken.iter().all(|(_, id, _)| id.as_deref() == Some("v7")));
        spoken.iter().map(|(text, ..)| text.clone()).collect()
    };
    assert!(neutts::sample("fr").starts_with(&texts[0]), "{texts:?}");
    let row = history::newest(&fixture.storage.database).unwrap().unwrap();
    assert_eq!(row.source_name.as_deref(), Some("Zoé"));
    assert_eq!(row.language_requested.as_deref(), Some("fr"));

    fixture
        .read
        .update(cx, |read, cx| read.set_own_voices(Vec::new(), cx));
    assert_eq!(
        fixture.storage.settings.get(NEUTTS_VOICE_SETTING),
        Some(json!(""))
    );
    assert_eq!(state(cx, &fixture)["spoken_voice"], neutts::DEFAULT_VOICE);
}

#[gpui_kit::test]
fn kokoro_reads_a_blend_of_three_voices_by_their_weights(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    fixture.read.update(cx, |read, cx| {
        read.set_weight(None, 50.0, cx).unwrap();
        read.add_blend_voice(cx).unwrap();
        read.set_blend_voice(0, "am_adam", cx).unwrap();
        read.add_blend_voice(cx).unwrap();
        read.set_blend_voice(1, "bf_emma", cx).unwrap();
        read.set_weight(Some(0), 25.0, cx).unwrap();
        read.set_weight(Some(1), 25.0, cx).unwrap();
        assert!(
            read.set_blend_voice(1, "am_adam", cx).is_err(),
            "a voice is in a blend once"
        );
        assert!(
            read.set_blend_voice(1, DEFAULT_VOICE, cx).is_err(),
            "not with itself"
        );
    });
    assert_eq!(
        state(cx, &fixture)["spoken_voice"],
        "af_heart:50+am_adam:25+bf_emma:25"
    );

    type_text(cx, &fixture, "Hello there.");
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, &fixture);
    let spoken = fixture.kokoro.spoken_voices();
    assert!(!spoken.is_empty());
    assert!(
        spoken
            .iter()
            .all(|voice| voice.as_deref() == Some("af_heart:50+am_adam:25+bf_emma:25")),
        "{spoken:?}"
    );
    let row = history::newest(&fixture.storage.database).unwrap().unwrap();
    assert_eq!(
        row.source_name.as_deref(),
        Some("Heart 50%, Adam 25%, Emma 25%")
    );
}

#[gpui_kit::test]
fn a_blend_takes_up_to_four_voices_and_drops_the_one_that_becomes_the_voice(
    cx: &mut TestAppContext,
) {
    let (fixture, cx) = open(cx);
    fixture.read.update(cx, |read, cx| {
        for _ in 1..MIX_MAX_VOICES {
            read.add_blend_voice(cx).unwrap();
        }
        assert!(read.add_blend_voice(cx).is_err(), "four voices at most");
    });
    let blended: Vec<&str> = fixture.read.read_with(cx, |read, _| {
        read.blend().iter().map(|(voice, _)| voice.id).collect()
    });
    assert_eq!(blended.len(), MIX_MAX_VOICES - 1);
    assert!(!blended.contains(&DEFAULT_VOICE));

    // The blended voice that becomes the voice leaves the blend.
    let chosen = blended[1];
    fixture
        .read
        .update(cx, |read, cx| read.set_voice(chosen, cx))
        .unwrap();
    let left: Vec<&str> = fixture.read.read_with(cx, |read, _| {
        read.blend().iter().map(|(voice, _)| voice.id).collect()
    });
    assert_eq!(left, [blended[0], blended[2]]);

    fixture.read.update(cx, |read, cx| {
        read.remove_blend_voice(0, cx).unwrap();
        read.remove_blend_voice(0, cx).unwrap();
        assert!(read.remove_blend_voice(0, cx).is_err());
    });
    assert_eq!(state(cx, &fixture)["spoken_voice"], chosen);
    assert_eq!(fixture.storage.settings.get(BLEND_SETTING), Some(json!("")));
}

#[gpui_kit::test]
fn a_blend_setting_with_unknown_or_repeated_voices_keeps_the_valid_ones(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    fixture
        .storage
        .settings
        .set(
            BLEND_SETTING,
            json!("am_adam:30+zz_nobody:40+am_adam:20+af_heart:50+bf_emma:500+bm_george:10"),
        )
        .unwrap();
    let blend: Vec<(&str, u8)> = fixture.read.read_with(cx, |read, _| {
        read.blend()
            .iter()
            .map(|(voice, weight)| (voice.id, *weight))
            .collect()
    });
    assert_eq!(blend, [("am_adam", 30), ("bm_george", 10)]);
}

#[test]
fn weights_snap_to_steps_of_five_between_five_and_one_hundred() {
    assert_eq!(snap_weight(32.0), 30);
    assert_eq!(snap_weight(33.0), 35);
    assert_eq!(snap_weight(0.0), 5);
    assert_eq!(snap_weight(-40.0), 5);
    assert_eq!(snap_weight(250.0), 100);
    assert_eq!(weight_position(5), 0.0);
    assert_eq!(weight_position(100), 1.0);
    for weight in MIX_WEIGHTS.step_by(usize::from(WEIGHT_STEP)) {
        let position = weight_position(weight);
        let back = f32::from(*MIX_WEIGHTS.start())
            + position * f32::from(MIX_WEIGHTS.end() - MIX_WEIGHTS.start());
        assert_eq!(snap_weight(back), weight, "slider round trip of {weight}");
    }
}

#[gpui_kit::test]
fn preview_reads_the_sample_with_the_blend_and_stays_out_of_history(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    fixture.read.update(cx, |read, cx| {
        read.set_voice("bm_george", cx).unwrap();
        read.set_speed(1.5, cx).unwrap();
        read.preview(cx).unwrap();
    });
    assert!(
        fixture
            .read
            .read_with(cx, |read, _| read.previewing() && read.starting())
    );
    run_all(cx, &fixture);
    assert!(!fixture.read.read_with(cx, |read, _| read.starting()));
    let spoken = fixture.kokoro.spoken.lock().unwrap().clone();
    assert!(!spoken.is_empty());
    assert!(spoken.iter().all(|(text, voice, speed)| {
        PREVIEW_TEXT.contains(text.trim()) && voice.as_deref() == Some("bm_george") && *speed == 1.5
    }));
    assert!(rows(&fixture).is_empty(), "a Preview is not a read");
    assert_eq!(
        state(cx, &fixture)["text_chars"],
        0,
        "the text is left alone"
    );
}

#[gpui_kit::test]
fn kokoro_without_its_model_says_to_download_it_and_play_is_refused(cx: &mut TestAppContext) {
    let (fixture, cx) = open_with(cx, no_model());
    type_text(cx, &fixture, "Hello there.");
    let state = state(cx, &fixture);
    assert_eq!(state["needs_model"], true);
    assert_eq!(
        state["unavailable"],
        "The Kokoro voice model is not downloaded. Download it in Models."
    );
    assert!(fixture.read.update(cx, |read, cx| read.play(cx)).is_err());
    assert!(
        fixture
            .read
            .update(cx, |read, cx| read.preview(cx))
            .is_err()
    );
    assert!(fixture.work.borrow().is_empty(), "nothing was spoken");
}

#[gpui_kit::test]
fn kokoro_that_is_updating_says_updating_and_points_to_models(cx: &mut TestAppContext) {
    let updating = FakeVoice::new(Err(SpeechError::new(
        SPEECH_UNAVAILABLE,
        format!("the Kokoro voice model {}", crate::tts_host::UPDATING),
    )));
    let (fixture, cx) = open_with(cx, updating);
    let state = state(cx, &fixture);
    assert_eq!(state["needs_model"], true);
    let why = state["unavailable"].as_str().unwrap();
    assert!(why.contains("updating") && why.contains("Models"), "{why}");
    assert!(!why.contains("Download"), "{why}");
}

#[gpui_kit::test]
fn a_speech_that_fails_later_tells_the_window(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let failed = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&failed);
    cx.update(|_, cx| {
        cx.subscribe(&fixture.read, move |_, event: &ReadFailed, _| {
            heard.borrow_mut().push(event.0.clone());
        })
        .detach();
    });
    *fixture.kokoro.fail.lock().unwrap() = Some(SPEECH_VOICE_MISSING);
    type_text(cx, &fixture, "Hello there.");
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, &fixture);
    assert_eq!(
        failed.borrow().as_slice(),
        ["That voice is not in the model. Choose another voice."]
    );
    assert_eq!(state(cx, &fixture)["playing"], false);
}

#[gpui_kit::test]
fn play_speaks_the_text_with_the_chosen_voice_and_speed(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    type_text(cx, &fixture, "One sentence. Another sentence.");
    fixture.read.update(cx, |read, cx| {
        read.set_voice("am_adam", cx).unwrap();
        read.set_speed(1.5, cx).unwrap();
        read.play(cx).unwrap();
    });
    assert!(fixture.read.read_with(cx, |read, _| read.playing()));
    run_all(cx, &fixture);
    let spoken = fixture.kokoro.spoken.lock().unwrap().clone();
    assert!(!spoken.is_empty());
    assert!(
        spoken
            .iter()
            .all(|(_, voice, speed)| voice.as_deref() == Some("am_adam") && *speed == 1.5)
    );
    let state = state(cx, &fixture);
    assert_eq!(state["complete"], true);
    assert!(state["audio_ms"].as_u64().unwrap() >= 100);
}

#[gpui_kit::test]
fn playback_starts_with_the_first_chunk_before_the_rest_is_made(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    type_text(cx, &fixture, &"A sentence of a few words here. ".repeat(12));
    fixture.read.update(cx, |read, cx| read.play(cx).unwrap());
    // The synthesis thread on a real thread: the first chunk is made, the second waits.
    let (tokens, gate) = std::sync::mpsc::channel();
    let engine = FakeVoice::kokoro();
    *engine.gate.lock().unwrap() = Some(gate);
    let synthesis = hushpen_speech::synthesize(engine, fixture_text(cx, &fixture), None, 1.0);
    tokens.send(()).unwrap();
    let first = synthesis
        .events()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    assert!(matches!(first, SpeechEvent::Audio { done: 1, total, .. } if total > 1));
    assert_eq!(state(cx, &fixture)["starting"], true, "no sound yet");

    fixture
        .read
        .update(cx, |read, cx| read.speech(first, true, cx));
    let playing = fixture.read.read_with(cx, |read, _| {
        read.read.audio.as_ref().unwrap().player.is_playing()
    });
    assert!(playing, "the first chunk plays at once");
    assert_eq!(state(cx, &fixture)["starting"], false);
    assert_eq!(
        state(cx, &fixture)["complete"],
        false,
        "the rest is still being made"
    );
    synthesis.cancel();
    drop(tokens);
}

fn fixture_text(cx: &mut VisualTestContext, fixture: &Fixture) -> String {
    cx.update(|_, cx| fixture.read.read(cx).text.read(cx).value().to_string())
}

#[gpui_kit::test]
fn play_with_no_text_says_what_to_do(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let refused = fixture.read.update(cx, |read, cx| read.play(cx));
    assert!(refused.unwrap_err().contains("no text"));
    assert!(fixture.read.read_with(cx, |read, _| read.error().is_some()));
}

#[gpui_kit::test]
fn stop_drops_speech_that_is_still_being_made(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    type_text(cx, &fixture, "Hello there.");
    fixture.read.update(cx, |read, cx| {
        read.play(cx).unwrap();
        read.stop(cx);
    });
    run_all(cx, &fixture);
    let state = state(cx, &fixture);
    assert_eq!(state["playing"], false);
    assert_eq!(state["audio_ms"], Value::Null);
}

#[gpui_kit::test]
fn export_writes_a_wav_of_the_speech(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    type_text(cx, &fixture, "Hello there.");
    let path = fixture.folder.path().join("speech.wav");
    fixture.read.update(cx, |read, cx| read.export(cx)).unwrap();
    cx.run_until_parked();
    let chosen = path.clone();
    cx.simulate_new_path_selection(move |_| Some(chosen.clone()));
    run_all(cx, &fixture);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert!(bytes.len() > CHUNK_SAMPLES * 2, "{} bytes", bytes.len());
    assert!(fixture.read.read_with(cx, |read, _| read.info().is_some()));
}

/// Plays "Hello there." and runs only its speech job, so the audio is complete and any job the
/// end of the speech queued still waits for a thread.
fn speak_to_the_end(cx: &mut VisualTestContext, fixture: &Fixture) {
    type_text(cx, fixture, "Hello there.");
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    let speech = fixture.work.borrow_mut().pop_front().unwrap();
    speech();
    cx.run_until_parked();
}

/// Exports the complete audio to `path` and leaves the write job waiting.
fn export_without_running(cx: &mut VisualTestContext, fixture: &Fixture, path: PathBuf) {
    fixture.read.update(cx, |read, cx| read.export(cx)).unwrap();
    cx.run_until_parked();
    cx.simulate_new_path_selection(move |_| Some(path.clone()));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_wav_of_an_export_is_written_off_the_ui_thread(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    speak_to_the_end(cx, &fixture);
    run_all(cx, &fixture);
    let path = fixture.folder.path().join("again.wav");
    export_without_running(cx, &fixture, path.clone());

    assert!(!path.exists(), "the UI thread wrote nothing");
    assert_eq!(fixture.work.borrow().len(), 1, "one write job waits");
    assert_eq!(state(cx, &fixture)["info"], Value::Null);

    run_all(cx, &fixture);
    assert_eq!(&std::fs::read(&path).unwrap()[..4], b"RIFF");
    let info = state(cx, &fixture)["info"].as_str().unwrap().to_owned();
    assert!(info.starts_with("Saved the audio to "), "{info}");
    assert_eq!(state(cx, &fixture)["error"], Value::Null);
}

#[gpui_kit::test]
fn a_failed_export_write_reaches_the_status_row(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    speak_to_the_end(cx, &fixture);
    run_all(cx, &fixture);
    let path = fixture.folder.path().join("no folder").join("again.wav");
    export_without_running(cx, &fixture, path);
    run_all(cx, &fixture);
    let state = state(cx, &fixture);
    let error = state["error"].as_str().unwrap();
    assert!(
        error.starts_with("The audio could not be saved to "),
        "{error}"
    );
    assert_eq!(state["info"], Value::Null);
}

#[gpui_kit::test]
fn the_audio_and_row_of_a_read_are_written_off_the_ui_thread(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let saved = count_saved(cx, &fixture);
    speak_to_the_end(cx, &fixture);
    assert_eq!(fixture.work.borrow().len(), 1, "one write job waits");
    assert!(rows(&fixture).is_empty(), "the row waits for its audio");
    let waiting = std::fs::read_dir(fixture.storage.data.audio_dir()).map_or(0, Iterator::count);
    assert_eq!(waiting, 0, "no audio on disk yet");

    run_all(cx, &fixture);
    let saved_rows = rows(&fixture);
    assert_eq!(saved_rows.len(), 1);
    let audio = fixture
        .storage
        .data
        .root()
        .join(saved_rows[0].audio_path.as_deref().unwrap());
    assert_eq!(&std::fs::read(audio).unwrap()[..4], b"RIFF");
    assert_eq!(saved.get(), 1);
}

#[gpui_kit::test]
fn a_read_whose_audio_cannot_be_written_keeps_its_text_only(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    // A file where the audio folder belongs makes the write fail.
    let audio = fixture.storage.data.audio_dir();
    let _ = std::fs::remove_dir_all(&audio);
    std::fs::write(&audio, b"in the way").unwrap();
    speak_to_the_end(cx, &fixture);
    run_all(cx, &fixture);
    let row = rows(&fixture).remove(0);
    assert_eq!(row.final_text.as_deref(), Some("Hello there."));
    assert_eq!(row.audio_path, None);
    assert_eq!(row.audio_removed_at, None);
}

#[gpui_kit::test]
fn a_text_file_opens_in_the_text_area(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let path = fixture.folder.path().join("notes.md");
    std::fs::write(&path, "# Title\n\nSome words.").unwrap();
    fixture
        .read
        .update(cx, |read, cx| read.open_text_file(path, cx));
    let chars = state(cx, &fixture)["text_chars"].as_u64().unwrap();
    assert!(chars > 0);
    let missing = fixture.folder.path().join("gone.txt");
    fixture
        .read
        .update(cx, |read, cx| read.open_text_file(missing, cx));
    assert!(fixture.read.read_with(cx, |read, _| read.error().is_some()));
}

/// The rows of the history, newest first.
fn rows(fixture: &Fixture) -> Vec<Row> {
    history::page(&fixture.storage.database, "", None, 50)
        .unwrap()
        .rows
}

/// Counts the reads that went into the history, as the window hears of them.
fn count_saved(cx: &mut VisualTestContext, fixture: &Fixture) -> Rc<std::cell::Cell<usize>> {
    let saved = Rc::new(std::cell::Cell::new(0));
    let counter = Rc::clone(&saved);
    cx.update(|_, cx| {
        cx.subscribe(&fixture.read, move |_, request: &ReadRequest, _| {
            if *request == ReadRequest::Saved {
                counter.set(counter.get() + 1);
            }
        })
        .detach();
    });
    saved
}

#[gpui_kit::test]
fn a_read_spoken_to_the_end_goes_in_history_with_its_audio(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let saved = count_saved(cx, &fixture);
    type_text(cx, &fixture, "Hello there.");
    fixture.read.update(cx, |read, cx| {
        read.set_voice("bf_emma", cx).unwrap();
        read.play(cx).unwrap();
    });
    run_all(cx, &fixture);

    let saved_rows = rows(&fixture);
    assert_eq!(saved_rows.len(), 1);
    let row = &saved_rows[0];
    assert_eq!(row.kind, "read");
    assert_eq!(row.status, "completed");
    assert_eq!(row.final_text.as_deref(), Some("Hello there."));
    assert_eq!(row.model_id.as_deref(), Some("kokoro"));
    assert_eq!(row.source_name.as_deref(), Some("Emma"));
    assert_eq!(row.language_requested.as_deref(), Some("en"));
    assert_eq!(row.insert_outcome.as_deref(), Some("none"));
    assert!(row.duration_ms >= 100, "{} ms", row.duration_ms);
    assert_eq!(row.audio_removed_at, None);
    let audio = fixture
        .storage
        .data
        .root()
        .join(row.audio_path.as_deref().unwrap());
    assert_eq!(&std::fs::read(audio).unwrap()[..4], b"RIFF");
    assert_eq!(saved.get(), 1);

    // Play again of the same speech is the same read.
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, &fixture);
    assert_eq!(rows(&fixture).len(), 1);
    assert_eq!(saved.get(), 1);
}

#[gpui_kit::test]
fn with_audio_kept_never_a_read_keeps_its_text_but_not_its_audio(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    fixture
        .storage
        .settings
        .set(hushpen_store::retention::SETTING, json!("never"))
        .unwrap();
    type_text(cx, &fixture, "Hello there.");
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, &fixture);
    let row = rows(&fixture).remove(0);
    assert_eq!(row.final_text.as_deref(), Some("Hello there."));
    assert_eq!(row.audio_path, None);
    assert!(row.audio_removed_at.is_some());
    let kept = std::fs::read_dir(fixture.storage.data.audio_dir())
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(kept, 0);
}

#[gpui_kit::test]
fn a_stopped_or_failed_read_leaves_no_history_row(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    type_text(cx, &fixture, "Hello there.");
    fixture.read.update(cx, |read, cx| {
        read.play(cx).unwrap();
        read.stop(cx);
    });
    run_all(cx, &fixture);
    *fixture.kokoro.fail.lock().unwrap() = Some(SPEECH_VOICE_MISSING);
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, &fixture);
    assert!(state(cx, &fixture)["error"].is_string());
    assert!(rows(&fixture).is_empty());
}

#[gpui_kit::test]
fn an_export_of_new_speech_goes_in_history_once(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    type_text(cx, &fixture, "Hello there.");
    for name in ["first.wav", "second.wav"] {
        let path = fixture.folder.path().join(name);
        fixture.read.update(cx, |read, cx| read.export(cx)).unwrap();
        cx.run_until_parked();
        cx.simulate_new_path_selection(move |_| Some(path.clone()));
        run_all(cx, &fixture);
    }
    assert!(fixture.folder.path().join("second.wav").is_file());
    assert_eq!(
        rows(&fixture).len(),
        1,
        "the second export reused the speech"
    );
}

const STORY: &str = "The first sentence is here. The second one follows it. A third one ends it.";

/// Plays [`STORY`] until all of it is made.
fn story(cx: &mut VisualTestContext, fixture: &Fixture) {
    type_text(cx, fixture, STORY);
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, fixture);
}

/// Whether the text is read, and where.
fn place(cx: &mut VisualTestContext, fixture: &Fixture) -> (bool, u64) {
    let state = state(cx, fixture);
    (
        state["reading"] == true,
        state["position_ms"].as_u64().unwrap(),
    )
}

#[gpui_kit::test]
fn a_pause_keeps_the_place_and_the_skips_move_it(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    story(cx, &fixture);
    let end = state(cx, &fixture)["total_ms"].as_u64().unwrap();
    assert!(end >= 100, "{end}");
    fixture.read.update(cx, |read, cx| read.seek(50, cx));
    fixture.read.update(cx, |read, cx| read.toggle(cx)).unwrap();
    assert_eq!(place(cx, &fixture), (false, 50));
    fixture.read.update(cx, |read, cx| read.toggle(cx)).unwrap();
    assert_eq!(place(cx, &fixture), (true, 50));
    fixture.read.update(cx, |read, cx| read.skip(-SKIP_MS, cx));
    assert_eq!(place(cx, &fixture).1, 0);
    fixture.read.update(cx, |read, cx| read.skip(SKIP_MS, cx));
    assert_eq!(place(cx, &fixture).1, end);
    assert_eq!(rows(&fixture).len(), 1, "one read");
}

#[gpui_kit::test]
fn a_click_on_a_sentence_reads_from_there(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    story(cx, &fixture);
    fixture.read.update(cx, |read, cx| {
        assert!(read.shows_read());
        read.read_from(2, cx);
    });
    let at = state(cx, &fixture);
    assert_eq!((&at["sentence"], &at["reading"]), (&json!(2), &json!(true)));
}

#[gpui_kit::test]
fn a_sample_of_a_voice_leaves_the_read_at_its_place(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    story(cx, &fixture);
    fixture.read.update(cx, |read, cx| {
        read.seek(50, cx);
        read.preview_voice("am_adam", cx).unwrap();
        assert!(!read.reading(), "the read waits");
        assert_eq!(read.previewed_voice(), Some("am_adam"));
    });
    run_all(cx, &fixture);
    let spoken = fixture.kokoro.spoken_voices();
    assert_eq!(spoken.last(), Some(&Some("am_adam".to_owned())));
    assert_eq!(
        state(cx, &fixture)["voice"],
        DEFAULT_VOICE,
        "the chosen voice stays"
    );
    fixture.read.update(cx, |read, cx| read.toggle(cx)).unwrap();
    assert_eq!(state(cx, &fixture)["previewing"], false);
    assert_eq!(place(cx, &fixture), (true, 50));
    assert_eq!(rows(&fixture).len(), 1, "the sample is not a read");
}

#[gpui_kit::test]
fn a_new_voice_goes_on_at_the_sentence_that_sounds(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    story(cx, &fixture);
    let before = fixture.kokoro.spoken_voices().len();
    fixture.read.update(cx, |read, cx| {
        read.read_from(1, cx);
        read.set_voice("am_adam", cx).unwrap();
        read.set_voice("bf_emma", cx).unwrap();
    });
    cx.executor().advance_clock(SETTLE * 2);
    run_all(cx, &fixture);
    let spoken = fixture.kokoro.spoken.lock().unwrap().clone();
    let anew: String = spoken[before..]
        .iter()
        .map(|(text, ..)| text.as_str())
        .collect();
    assert!(anew.starts_with("The second one"), "{anew}");
    assert!(
        spoken[before..]
            .iter()
            .all(|(_, voice, _)| voice.as_deref() == Some("bf_emma")),
        "only the last choice speaks"
    );
    assert_eq!(state(cx, &fixture)["sentence"], 1);
}

#[gpui_kit::test]
fn one_file_that_cannot_be_read_leaves_the_others(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let good = fixture.folder.path().join("good.txt");
    std::fs::write(&good, "Some words.").unwrap();
    let paths = [fixture.folder.path().join("gone.txt"), good];
    fixture
        .read
        .update(cx, |read, cx| read.open_text_files(&paths, cx));
    let state = state(cx, &fixture);
    assert_eq!(state["text_chars"], 11);
    assert!(state["error"].is_string());
}

const TWO_PARTS: &str = "One short line to begin with, so the voice starts at once here. \
    Then a second sentence follows it. And a third one ends the text.";

/// A line of only signs, too long to stand in one part with the words before it.
fn signs() -> String {
    "*".repeat(80)
}

#[gpui_kit::test]
fn a_last_sentence_with_no_sound_is_a_place_like_any_other(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    type_text(
        cx,
        &fixture,
        &format!(
            "One short line to begin with, so the voice starts here.\n{}",
            signs()
        ),
    );
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    // A click on the signs while the voice still works, then once it is done.
    for _ in 0..2 {
        fixture.read.update(cx, |read, cx| read.read_from(1, cx));
        run_all(cx, &fixture);
        let now = state(cx, &fixture);
        assert_eq!(now["complete"], true, "{now}");
        assert_eq!(now["position_ms"], now["audio_ms"], "{now}");
        assert_eq!(now["playing"], false, "nothing is left to hear: {now}");
        assert_eq!(now["sentence"], 1, "{now}");
    }
    fixture.read.update(cx, |read, cx| read.read_from(0, cx));
    let now = state(cx, &fixture);
    assert_eq!(
        (&now["position_ms"], &now["playing"]),
        (&json!(0), &json!(true))
    );
}

#[gpui_kit::test]
fn a_text_with_no_sound_at_all_stands_still(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let text = format!("\u{3053}\u{3093}\n{}", signs());
    type_text(cx, &fixture, &text);
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, &fixture);
    fixture.read.update(cx, |read, cx| {
        read.read_from(0, cx);
        read.read_from(1, cx);
        read.seek(500, cx);
    });
    let now = state(cx, &fixture);
    assert_eq!(now["complete"], true, "{now}");
    assert_eq!(now["playing"], false, "{now}");
    assert_eq!(
        (&now["position_ms"], &now["total_ms"]),
        (&json!(0), &json!(0))
    );
    assert!(rows(&fixture).is_empty(), "nothing was read");
}

/// Lets the timer of a read run, which keeps its place.
fn tick(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(PLAYING_TICK * 2);
    cx.run_until_parked();
}

/// Reads [`TWO_PARTS`], stops where its second sentence starts, and puts other text on the page. Returns the place.
fn stop_on_the_way(cx: &mut VisualTestContext, fixture: &Fixture) -> u64 {
    type_text(cx, fixture, TWO_PARTS);
    fixture.read.update(cx, |read, cx| read.play(cx)).unwrap();
    run_all(cx, fixture);
    let at = state(cx, fixture)["audio_ms"].as_u64().unwrap() / 2;
    fixture.read.update(cx, |read, cx| {
        read.seek(at, cx);
        read.edit(cx);
    });
    tick(cx);
    type_text(cx, fixture, "Something else.");
    at
}

fn recents(cx: &mut VisualTestContext, fixture: &Fixture) -> Vec<Recent> {
    fixture
        .read
        .read_with(cx, |read, _| read.recents().to_vec())
}

#[gpui_kit::test]
fn an_earlier_text_goes_on_where_it_stopped_with_the_sound_it_has(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let at = stop_on_the_way(cx, &fixture);
    let listed = recents(cx, &fixture);
    assert_eq!(listed.len(), 1);
    assert!(listed[0].title.starts_with("One short line"));
    assert!(listed[0].detail.ends_with(" left, Heart"), "{listed:?}");
    assert!((0.4..0.6).contains(&listed[0].heard), "{listed:?}");
    assert!(listed[0].has_audio);

    let spoken = fixture.kokoro.spoken_voices().len();
    fixture
        .read
        .update(cx, |read, cx| read.go_on_with(&listed[0].id, cx))
        .unwrap();
    run_all(cx, &fixture);
    assert_eq!(fixture_text(cx, &fixture), TWO_PARTS);
    let now = state(cx, &fixture);
    assert_eq!(now["reading"], true, "{now}");
    assert_eq!(now["position_ms"], at);
    assert_eq!(fixture.kokoro.spoken_voices().len(), spoken, "nothing anew");
    assert_eq!(rows(&fixture).len(), 1);
}

#[gpui_kit::test]
fn an_earlier_text_without_its_sound_is_spoken_anew_to_its_place(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let at = stop_on_the_way(cx, &fixture);
    let row = rows(&fixture).remove(0);
    let root = fixture.storage.data.root();
    std::fs::remove_file(root.join(row.audio_path.unwrap())).unwrap();
    fixture
        .read
        .update(cx, |read, cx| read.go_on_with(&row.id, cx))
        .unwrap();
    run_all(cx, &fixture);
    let now = state(cx, &fixture);
    assert_eq!(now["playing"], true, "{now}");
    let position = now["position_ms"].as_u64().unwrap();
    assert!(position.abs_diff(at) <= 2, "{position} for {at}");
    assert_eq!(rows(&fixture).len(), 1, "History keeps one row of it");
}

#[gpui_kit::test]
fn a_text_heard_to_its_end_starts_over_and_keeps_its_file_name(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    let path = fixture.folder.path().join("rivers.txt");
    std::fs::write(&path, TWO_PARTS).unwrap();
    fixture.read.update(cx, |read, cx| {
        read.open_text_file(path, cx);
        read.play(cx).unwrap();
    });
    run_all(cx, &fixture);
    let end = state(cx, &fixture)["audio_ms"].as_u64().unwrap();
    fixture.read.update(cx, |read, cx| {
        read.seek(end, cx);
        read.edit(cx);
    });
    tick(cx);
    let listed = recents(cx, &fixture);
    assert_eq!(listed[0].title, "rivers.txt");
    assert_eq!(listed[0].detail, "Played to the end, Heart");
    fixture
        .read
        .update(cx, |read, cx| read.go_on_with(&listed[0].id, cx))
        .unwrap();
    run_all(cx, &fixture);
    let now = state(cx, &fixture);
    assert_eq!(
        (&now["reading"], &now["position_ms"]),
        (&json!(true), &json!(0))
    );
}

#[gpui_kit::test]
fn a_text_deleted_in_history_leaves_the_list(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx);
    stop_on_the_way(cx, &fixture);
    let id = recents(cx, &fixture).remove(0).id;
    history::delete(&fixture.storage.database, &id).unwrap();
    let refused = fixture.read.update(cx, |read, cx| read.go_on_with(&id, cx));
    assert!(refused.unwrap_err().contains("no longer in History"));
    assert!(recents(cx, &fixture).is_empty());
}
