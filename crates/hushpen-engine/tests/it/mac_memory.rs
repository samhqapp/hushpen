//! HUSHPEN_MEM_MODELS=/path/to/models/whisper cargo test --release -p hushpen-engine
//! --features heavy --test it mac_memory:: -- --ignored --nocapture --test-threads=1
//! Use a release worker with the bundled VAD alongside it and a prepared Nano model.

use super::child::start_client;
use hushpen_core::idle::Idle;
use hushpen_engine::{JobOutcome, LoadSpec, Timing, TranscribeSpec};
use std::mem::{MaybeUninit, size_of_val};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn resident_model(pid: i32, file: &[u8]) -> u64 {
    let mut region = MaybeUninit::<libc::proc_regionwithpathinfo>::uninit();
    let len = size_of_val(&region) as i32;
    let mut address = 0;
    let mut pages = 0;
    // SAFETY: proc_pidinfo writes one complete region on success. The path is bounded
    // by vip_path even when the kernel supplies no terminator.
    unsafe {
        while libc::proc_pidinfo(
            pid,
            libc::PROC_PIDREGIONPATHINFO,
            address,
            region.as_mut_ptr().cast(),
            len,
        ) == len
        {
            let r = region.assume_init_ref();
            let info = &r.prp_prinfo;
            let end = info.pri_address + info.pri_size;
            assert!(end > address);
            address = end;
            let name = r.prp_vip.vip_path.as_flattened();
            let name = std::slice::from_raw_parts(name.as_ptr().cast::<u8>(), name.len());
            let path = name.split(|b| *b == 0).next().unwrap();
            if path.ends_with(file) || path.ends_with(b".packed") {
                pages += u64::from(
                    info.pri_pages_resident
                        .saturating_sub(info.pri_pages_dirtied),
                );
            }
        }
        assert!(address > 0, "cannot read model mappings for {pid}");
        pages * libc::sysconf(libc::_SC_PAGESIZE) as u64
    }
}

fn sample(pid: i32, file: &[u8]) -> (u64, u64) {
    let mut usage = MaybeUninit::<libc::rusage_info_v4>::uninit();
    // SAFETY: v4 selects the matching output structure and zero means success.
    let usage = unsafe {
        assert_eq!(
            libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, usage.as_mut_ptr().cast()),
            0
        );
        usage.assume_init()
    };
    let charged = usage.ri_phys_footprint;
    (charged + resident_model(pid, file), charged)
}

fn check(file: &str, baseline_mb: u64) {
    let root =
        PathBuf::from(std::env::var_os("HUSHPEN_MEM_MODELS").expect("set HUSHPEN_MEM_MODELS"));
    let started = start_client(Timing::default());
    let client = started.client;
    let pid = client.status().pid.unwrap();
    let loaded = client
        .load_model(LoadSpec {
            path: root.join(file),
            gpu: true,
            threads: 8,
            idle: Idle::KEEP,
            keep: false,
        })
        .wait()
        .expect("load model");
    assert!(loaded.gpu, "expected the Mac GPU path");
    let mut pids = vec![pid as i32];
    if file.contains("nano") {
        let mut helper = [0i32; 2];
        // SAFETY: the system writes at most the supplied number of bytes.
        let count = unsafe {
            libc::proc_listchildpids(
                pid as i32,
                helper.as_mut_ptr().cast(),
                size_of_val(&helper) as i32,
            )
        };
        assert!(count > 0 && helper[0] > 0, "missing Nano helper");
        pids.push(helper[0]);
    }
    let measure = || {
        pids.iter()
            .map(|&p| sample(p, file.as_bytes()))
            .fold((0, 0), |(a, b), (total, charged)| (a + total, b + charged))
    };
    let mut peak = measure();
    let result = std::thread::scope(|scope| {
        let job = client.transcribe(TranscribeSpec {
            wav_path: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/speech-short.wav"),
            language: None,
            prompt: None,
        });
        let waiter = scope.spawn(move || job.wait());
        while !waiter.is_finished() {
            peak = peak.max(measure());
            std::thread::sleep(Duration::from_millis(10));
        }
        waiter.join().unwrap()
    });
    assert!(matches!(result, JobOutcome::Done(done) if !done.text.is_empty()));
    assert_eq!(client.status().pid, Some(pid));
    peak = peak.max(measure());
    let (_, load_and_job) = super::memory::footprint(pid);
    client.shutdown();
    let high = peak.0.max(load_and_job);
    println!(
        "{file} peak {high}, sampled total {}, charged {}",
        peak.0, peak.1
    );
    assert!(
        high <= baseline_mb * 1_150_000,
        "{file} grew over 15% from {baseline_mb} MB. Inspect the worker and model mappings."
    );
}

macro_rules! peak {
    ($name:ident, $file:literal, $mb:literal) => {
        #[test]
        #[ignore = "requires a local Mac model"]
        fn $name() {
            check($file, $mb);
        }
    };
}

// M4 Pro, decimal MB rounded up, before the 15% allowance.
peak!(base, "ggml-base-q5_1.bin", 270);
peak!(small, "ggml-small-q5_1.bin", 466);
peak!(turbo, "ggml-large-v3-turbo-q5_0.bin", 855);
peak!(parakeet, "ggml-parakeet-tdt-0.6b-v3-q4_k.bin", 574);
peak!(mini, "tdt_ctc-110m-q8_0.gguf", 335);
peak!(unified, "nemotron-labs-unified-asr-0.6b-q8_0.gguf", 948);
peak!(cohere, "cohere-transcribe-2-q4_k.gguf", 1473);
peak!(nano, "cohere-transcribe-2-nano-q8_0.gguf", 669);
