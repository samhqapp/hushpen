//! Standalone Linux check for the vendored decoder. Run via memory_check.sh.
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    time::{Duration, Instant},
};
use tinyasr::{DEFAULT_BEAM, Models, Transcription};
#[path = "../crates/hushpen-core/src/reclaim.rs"]
mod reclaim;

fn resident() -> u64 {
    let status = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let rss = status.lines().find(|s| s.starts_with("Rss:")).unwrap();
    rss.split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u64>()
        .unwrap()
        * 1024
}

fn main() {
    reclaim::prepare_speech_heap();
    let full = std::env::args().any(|arg| arg == "--full");
    let mut wav = fs::File::open(if full {
        "len_300.wav"
    } else {
        "speech-short.wav"
    })
    .unwrap();
    let mut bytes = [0; 32000];
    wav.read_exact(&mut bytes).unwrap();
    let offset = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
    wav.seek(SeekFrom::Start(offset as u64)).unwrap();
    let mut models = Models::load_file("model.tzf", "vad.onnx").unwrap();
    models.set_threads(4);
    let limit = fs::metadata("model.tzf").unwrap().len() + 60_000_000;
    println!("loaded {}", resident());
    let mut second = 0;
    let mut tenth = 0;
    let mut block = [0.; 16000];
    for i in (if full { -2 } else { 1 })..=10 {
        let secs = match i {
            -2 => 5,
            -1 => 60,
            0 => 1800,
            _ if full => 15,
            _ => 2,
        };
        let start = Instant::now();
        let mut text = String::new();
        let mut decoder = Transcription::new(&models, "en", DEFAULT_BEAM).unwrap();
        for _ in 0..secs {
            let mut filled = 0;
            while filled < bytes.len() {
                let count = wav.read(&mut bytes[filled..]).unwrap();
                if count == 0 {
                    wav.seek(SeekFrom::Start(offset as u64)).unwrap();
                }
                filled += count;
            }
            for (x, b) in block.iter_mut().zip(bytes.chunks_exact(2)) {
                *x = f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.;
            }
            decoder.push(&block);
            for word in decoder.by_ref().flatten() {
                text.push_str(&word.text);
            }
        }
        decoder.finish();
        for word in decoder.flatten() {
            text.push_str(&word.text);
        }
        reclaim::release_unused();
        let elapsed = start.elapsed();
        let rss = resident();
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        text.hash(&mut hash);
        println!("{i} {secs}s {elapsed:?} {rss} {}", hash.finish());
        if i == 2 {
            second = rss;
        }
        if i == 10 {
            tenth = rss;
        }
    }
    std::thread::sleep(Duration::from_secs(if full { 60 } else { 1 }));
    let rest = resident();
    println!("rest {rest}");
    std::hint::black_box(&models);
    assert!(
        tenth * 10 <= second * 11,
        "decoder grew over 10% from {second} to {tenth} bytes"
    );
    assert!(
        rest <= limit,
        "idle decoder retained {rest} bytes, limit {limit}"
    );
}
