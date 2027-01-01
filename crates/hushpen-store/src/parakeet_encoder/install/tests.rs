use super::*;
use crate::net::fetch::{FetchError, Fetcher, Response};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

#[test]
fn same_source_and_revision_for_all_five_files() {
    let pins = catalog::parakeet_encoder();
    assert_eq!(pins.len(), 5);
    assert_eq!(pins.iter().map(|f| f.bytes).sum::<u64>(), 446_150_618);
    for file in pins {
        Policy::model_download().check_start(&file.url).unwrap();
        assert_eq!(
            file.url,
            format!(
                "https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v3-coreml/resolve/7dd20fe6b1797d35f5e3307e8b1732d9a178edfe/Encoder.mlmodelc/{}",
                file.file
            )
        );
    }
}

struct Broken;
impl Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::ConnectionReset.into())
    }
}

enum Source {
    Wrong,
    Interrupted,
    Resumed,
    Good,
}
impl Fetcher for Source {
    fn get(&self, _: &str, from: Option<u64>) -> Result<Response, FetchError> {
        let body: Box<dyn Read + Send> = match self {
            Self::Wrong => Box::new(Cursor::new(b"oops")),
            Self::Interrupted => Box::new(Cursor::new(b"da").chain(Broken)),
            Self::Resumed => {
                assert_eq!(from, Some(2));
                Box::new(Cursor::new(b"ta"))
            }
            Self::Good => Box::new(Cursor::new(b"data")),
        };
        Ok(Response {
            status: if from.is_some() { 206 } else { 200 },
            location: None,
            content_length: Some(4 - from.unwrap_or_default()),
            range_start: from,
            body,
        })
    }
}

#[test]
fn only_a_complete_verified_folder_becomes_visible() {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::open(tmp.path()).unwrap();
    let root = data.whisper_models_dir();
    let bundle = root.join(BUNDLE);
    let file = |name: &str| ModelFile {
        file: name.into(),
        bytes: 4,
        sha256: model_files::hex(&Sha256::digest(b"data")),
        url: catalog::parakeet_encoder()[0].url.clone(),
        replaces: Vec::new(),
    };
    let parent = file("parent.bin");
    model_files::install_bundled(&root.join(&parent.file), b"data", &parent.sha256).unwrap();
    let pins = [file("weights/weight.bin")];
    let fetch = |source: Source, report: &mut dyn FnMut(Progress)| {
        let downloader = Downloader::new(Policy::model_download(), Box::new(source));
        run(&data, &parent, &pins, &downloader, report)
    };
    assert_eq!(
        fetch(Source::Wrong, &mut |_| {}).unwrap_err().code,
        MODEL_HASH_MISMATCH
    );
    assert!(!bundle.exists());
    assert!(fetch(Source::Interrupted, &mut |_| {}).is_err());
    assert!(!bundle.exists());
    assert_eq!(fs::read(partial(&data, &pins[0])).unwrap(), b"da");
    assert_eq!(
        fetch(Source::Resumed, &mut |progress| {
            if matches!(progress, Progress::Bytes { done: 2, .. }) {
                cancel(&data);
            }
        })
        .unwrap(),
        Outcome::Cancelled
    );
    assert!(!bundle.exists());
    assert_eq!(fs::read(partial(&data, &pins[0])).unwrap(), b"da");
    assert_eq!(fetch(Source::Resumed, &mut |_| {}).unwrap(), Outcome::Done);
    assert!(complete(&bundle, &pins));
    fs::remove_file(bundle.join(&pins[0].file)).unwrap();
    assert!(!complete(&bundle, &pins));
    assert_eq!(state(&data), State::Incomplete);
    assert_eq!(
        fetch(Source::Good, &mut |p| {
            if p == Progress::Verifying {
                cancel(&data);
            }
        })
        .unwrap(),
        Outcome::Cancelled
    );
    assert!(!complete(&bundle, &pins));
    assert_eq!(
        fetch(Source::Good, &mut |p| {
            if p == Progress::Verifying {
                delete(&data).unwrap();
            }
        })
        .unwrap(),
        Outcome::Cancelled
    );
    assert_eq!(state(&data), State::Missing);
    assert!(!root.join(STAGE).exists());
    assert!(!bundle.exists());
}

#[test]
#[ignore = "requires local Parakeet model files"]
fn real_bundle_survives_reopen_and_fails_closed_when_incomplete() {
    let tmp = tempfile::tempdir().unwrap();
    let source = PathBuf::from(std::env::var_os("HUSHPEN_ENCODER_TEST").unwrap());
    let data = DataDir::open(tmp.path()).unwrap();
    let root = data.whisper_models_dir();
    let bundle = root.join(BUNDLE);
    let model = root.join("ggml-parakeet-tdt-0.6b-v3-q4_k.bin");
    for file in catalog::parakeet_encoder() {
        let path = bundle.join(&file.file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(source.join(&file.file), &path).unwrap();
        model_files::verify(&path, file.bytes, &file.sha256, |_| true).unwrap();
    }
    assert_eq!(state(&DataDir::open(tmp.path()).unwrap()), State::Ready);
    assert_eq!(super::super::installed(&model), Some(bundle.clone()));
    fs::remove_file(bundle.join("analytics/coremldata.bin")).unwrap();
    assert!(super::super::installed(&model).is_none());
    delete(&data).unwrap();
    assert_eq!(state(&data), State::Missing);
}
