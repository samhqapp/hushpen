use super::*;
use crate::models::testkit::{self, Rig, settle};
use crate::read_aloud::{NEUTTS_VOICE_SETTING, Parts as ReadParts};
use gpui_kit::{TestAppContext, VisualTestContext};
use hushpen_engine::Transcription;
use hushpen_speech::{Pcm, SpeechEngine, SpeechError, Voice};
use std::sync::Mutex;

/// A voice model that says nothing.
struct Mute;

impl SpeechEngine for Mute {
    fn available(&self) -> bool {
        true
    }

    fn voices(&self) -> Result<Vec<Voice>, SpeechError> {
        Ok(Vec::new())
    }

    fn speak(&self, _: &str, _: Option<&str>, _: f32) -> Result<Pcm, SpeechError> {
        Ok(Pcm {
            rate: neutts::SAMPLE_RATE,
            samples: vec![0.0; 10],
        })
    }
}

struct Fixture {
    library: Entity<VoiceLibrary>,
    rig: Rig,
    /// What the voice worker answers.
    made: Arc<Mutex<Result<u32, String>>>,
}

const WEIGHTS: &[u8] = b"weights";
/// The sha256 of [`WEIGHTS`].
const WEIGHTS_SHA: &str = "9a129038d9a00aed0cf6a7ea059ca50a813449061ab87848cf1a13eafdf33b2c";

/// NeuTTS and its add-ons as files of a few bytes. `ready` are on disk already.
fn open<'a>(
    cx: &'a mut TestAppContext,
    ready: &[&str],
    heard: Option<(&'static str, &'static str)>,
) -> (Fixture, &'a mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let model = |id: &str, kind: &str| {
        json!({"id": id, "kind": kind, "name": id, "license": "MIT", "languages": "neutts",
            "files": [{"file": format!("{id}.gguf"), "bytes": WEIGHTS.len(),
                "sha256": WEIGHTS_SHA,
                "url": format!("https://huggingface.co/test/repo/resolve/main/{id}.gguf")}]})
    };
    let catalog = testkit::leak(json!({
        "whisper": [],
        "voice": [model(neutts::MODEL_ID, "voice")],
        "voice_extras": [
            model(neutts::ENCODER_ID, "voice_extra"),
            model(neutts::JAPANESE_ID, "voice_extra"),
        ],
    }));
    let rig = testkit::rig(
        cx,
        catalog,
        Arc::new(|_, _, _| unreachable!("nothing downloads")),
        |storage| {
            let folder = storage.data.tts_models_dir().join(neutts::MODEL_ID);
            std::fs::create_dir_all(&folder).unwrap();
            for id in ready {
                let file = folder.join(format!("{id}.gguf"));
                std::fs::write(&file, WEIGHTS).unwrap();
                hushpen_store::model_files::write_stamp(&file, WEIGHTS_SHA).unwrap();
            }
        },
    );
    settle(cx, &rig);
    let spawn: Spawner = {
        let work = Rc::clone(&rig.work);
        Rc::new(move |job| {
            work.borrow_mut().push_back(job);
            Ok(())
        })
    };
    let made = Arc::new(Mutex::new(Ok(0)));
    let answer = Arc::clone(&made);
    let window = cx.add_empty_window();
    let library = window.update(|window, cx| {
        let read = cx.new(|cx| {
            let parts = ReadParts {
                storage: Rc::clone(&rig.storage),
                kokoro: Arc::new(Mute),
                phonon: Arc::new(Mute),
                neutts: Arc::new(Mute),
                spawn: Rc::clone(&spawn),
                silent: true,
            };
            ReadAloud::new(parts, window, cx)
        });
        let parts = Parts {
            storage: Rc::clone(&rig.storage),
            mic: None,
            models: rig.models.clone(),
            read,
            hear: Arc::new(move |spec, _, _| {
                assert!(spec.path.is_file(), "the clip is there to listen to");
                match heard {
                    Some((text, language)) => JobOutcome::Done(Transcription {
                        text: text.into(),
                        language: language.into(),
                        segments: Vec::new(),
                        audio_ms: 0,
                        decode_ms: 0,
                    }),
                    None => JobOutcome::Cancelled,
                }
            }),
            make: Arc::new(move |folder| {
                assert!(folder.join(CLIP_FILE).is_file());
                let answer = answer.lock().unwrap().clone();
                if answer.is_ok() {
                    std::fs::write(folder.join(neutts::VOICE_FILE), b"voice").unwrap();
                }
                answer
            }),
            spawn,
            silent: true,
        };
        cx.new(|cx| VoiceLibrary::new(parts, window, cx))
    });
    let fixture = Fixture { library, rig, made };
    settle(window, &fixture.rig);
    (fixture, window)
}

/// NeuTTS and its voice encoder, without Japanese.
const READY: [&str; 2] = [neutts::MODEL_ID, neutts::ENCODER_ID];

fn state(cx: &mut VisualTestContext, fixture: &Fixture) -> Value {
    cx.update(|_, cx| fixture.library.read(cx).state_json(cx))
}

/// Opens the page of a new voice and loads `seconds` of a tone after a second of quiet, the way
/// speech sits in a take.
fn load(cx: &mut VisualTestContext, fixture: &Fixture, seconds: f32) {
    let rate = neutts::SAMPLE_RATE;
    let mut samples = vec![0.0; rate as usize];
    samples.extend(
        (0..(seconds * rate as f32) as usize)
            .map(|n| 0.3 * (n as f32 * 220.0 * std::f32::consts::TAU / rate as f32).sin()),
    );
    let path = fixture.rig.storage.data.voices_dir().with_extension("wav");
    let clip = Clip {
        samples,
        cut: false,
    };
    clip.write(&path).unwrap();
    fixture.library.update(cx, |me, cx| {
        me.turn_to(Page::Add, cx);
        me.load_file(path, cx);
    });
    settle(cx, &fixture.rig);
}

/// Makes a voice called `name` and returns its id.
fn add(cx: &mut VisualTestContext, fixture: &Fixture, name: &str) -> String {
    load(cx, fixture, 6.0);
    fixture.library.update(cx, |me, cx| {
        me.set_name(name.into(), cx);
        me.set_words("The bus was late.".into(), cx);
    });
    cx.run_until_parked();
    fixture.library.update(cx, |me, cx| me.save(cx)).unwrap();
    settle(cx, &fixture.rig);
    let state = state(cx, fixture);
    let voices = state["voices"].as_array().unwrap();
    let voice = voices.iter().find(|voice| voice["name"] == name).unwrap();
    voice["id"].as_str().unwrap().to_owned()
}

#[gpui_kit::test]
fn a_recording_becomes_a_voice_that_read_aloud_uses(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx, &READY, Some((" Le bus est en retard. ", "fr")));
    load(cx, &fixture, 6.0);
    let ready = state(cx, &fixture);
    assert_eq!(ready["words"], "Le bus est en retard.");
    assert_eq!(ready["language"], "fr");
    assert_eq!(ready["name"], "My voice", "the field offers a free name");
    let ms = ready["clip"]["duration_ms"].as_u64().unwrap();
    assert!(ms.abs_diff(6_100) < 300, "the quiet is trimmed: {ms} ms");

    *fixture.made.lock().unwrap() = Ok(1);
    fixture.library.update(cx, |me, cx| me.save(cx)).unwrap();
    assert_eq!(state(cx, &fixture)["work"]["state"], "making");
    settle(cx, &fixture.rig);
    let saved = state(cx, &fixture);
    assert_eq!(saved["sheet"], "list");
    assert_eq!(saved["voices"][0]["words"], "Le bus est en retard.");
    assert_eq!(saved["used"], saved["voices"][0]["id"]);
    assert_eq!(saved["notice"].as_str(), neutts::warning(1));
    let data = &fixture.rig.storage.data;
    let left: Vec<_> = std::fs::read_dir(data.voices_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 1, "only the voice stays: {left:?}");
}

#[gpui_kit::test]
fn typed_words_stay_and_heard_words_go_with_their_recording(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx, &READY, Some(("The bus was late.", "en")));
    load(cx, &fixture, 6.0);
    load(cx, &fixture, 3.0);
    assert_eq!(state(cx, &fixture)["words"], "The bus was late.");
    fixture
        .library
        .update(cx, |me, cx| me.set_words("My own words.".into(), cx));
    load(cx, &fixture, 4.0);
    assert_eq!(state(cx, &fixture)["words"], "My own words.");
}

#[gpui_kit::test]
fn a_short_recording_and_missing_words_say_what_to_do(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx, &READY, None);
    load(cx, &fixture, 0.5);
    let short = state(cx, &fixture);
    assert!(short["notice"].as_str().unwrap().contains("too short"));
    assert_eq!(short["clip"], Value::Null);
    let can_save = |me: &VoiceLibrary, cx: &App| me.can_save(cx);
    assert!(
        fixture.library.read_with(cx, can_save),
        "Create says what is missing"
    );
    let save = |cx: &mut VisualTestContext| fixture.library.update(cx, |me, cx| me.save(cx));
    assert!(save(cx).unwrap_err().contains("choose a file"));
    load(cx, &fixture, 6.0);
    assert!(save(cx).is_err(), "no words");
    assert_eq!(state(cx, &fixture)["voices"], json!([]));
}

#[gpui_kit::test]
fn a_voice_waits_for_the_models_it_needs(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx, &[neutts::MODEL_ID], Some(("The bus was late.", "en")));
    load(cx, &fixture, 6.0);
    assert_eq!(state(cx, &fixture)["missing"], json!([neutts::ENCODER_ID]));
    let refused = fixture.library.update(cx, |me, cx| me.save(cx));
    assert!(refused.unwrap_err().contains("not downloaded"));
    fixture
        .library
        .update(cx, |me, cx| me.set_language("ja", cx));
    assert_eq!(
        state(cx, &fixture)["missing"],
        json!([neutts::ENCODER_ID, neutts::JAPANESE_ID])
    );
}

#[gpui_kit::test]
fn a_voice_that_cannot_be_made_leaves_its_recording_and_no_voice(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx, &READY, Some(("The bus was late.", "en")));
    *fixture.made.lock().unwrap() = Err("the model could not be read".into());
    load(cx, &fixture, 6.0);
    fixture.library.update(cx, |me, cx| me.save(cx)).unwrap();
    settle(cx, &fixture.rig);
    let failed = state(cx, &fixture);
    assert_eq!(
        (&failed["sheet"], &failed["voices"]),
        (&json!("add"), &json!([]))
    );
    assert!(
        failed["notice"]
            .as_str()
            .unwrap()
            .contains("could not be read")
    );
    assert_ne!(failed["clip"], Value::Null, "it can be tried again");
}

#[gpui_kit::test]
fn names_stay_unique_and_a_deleted_voice_lets_go_of_read_aloud(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx, &READY, None);
    let anna = add(cx, &fixture, "Anna");
    let ben = add(cx, &fixture, "Ben");
    let rename = |cx: &mut VisualTestContext, name: &str| {
        fixture
            .library
            .update(cx, |me, cx| me.start_rename(&anna, cx));
        cx.run_until_parked();
        let field = fixture.library.read_with(cx, |me, _| me.rename.clone());
        cx.update(|window, cx| {
            field.update(cx, |field, cx| field.set_value(name.to_owned(), window, cx))
        });
        fixture
            .library
            .update(cx, |me, cx| me.save_rename(None, cx))
    };
    assert!(rename(cx, "ben").is_err());
    assert!(rename(cx, "  ").is_err());
    rename(cx, "Anna at home").unwrap();
    let renamed = state(cx, &fixture);
    assert_eq!(renamed["renaming"], Value::Null);
    assert_eq!(renamed["used"], json!(ben), "the newest voice is in use");

    fixture
        .library
        .update(cx, |me, cx| me.delete(&ben, cx))
        .unwrap();
    let left = state(cx, &fixture);
    assert_eq!(left["voices"].as_array().unwrap().len(), 1);
    assert_eq!(left["voices"][0]["name"], "Anna at home");
    assert_eq!(left["used"], Value::Null);
    let settings = &fixture.rig.storage.settings;
    assert_eq!(settings.get(NEUTTS_VOICE_SETTING), Some(json!("")));
}

#[gpui_kit::test]
fn closing_the_sheet_drops_a_recording_but_not_a_voice_being_made(cx: &mut TestAppContext) {
    let (fixture, cx) = open(cx, &READY, Some(("The bus was late.", "en")));
    load(cx, &fixture, 6.0);
    fixture.library.update(cx, |me, cx| me.dismiss(cx));
    fixture.library.update(cx, |me, cx| me.open(None, cx));
    cx.run_until_parked();
    let again = state(cx, &fixture);
    assert_eq!(
        (&again["clip"], &again["words"]),
        (&Value::Null, &json!(""))
    );

    load(cx, &fixture, 6.0);
    fixture.library.update(cx, |me, cx| me.save(cx)).unwrap();
    fixture.library.update(cx, |me, cx| me.dismiss(cx));
    settle(cx, &fixture.rig);
    let made = state(cx, &fixture);
    assert_eq!(made["sheet"], Value::Null);
    assert_eq!(made["used"], made["voices"][0]["id"]);
}
