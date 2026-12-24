//! The Kokoro model file sherpa-onnx loads. The pinned weights carry no metadata, and
//! sherpa-onnx stops the process without `sample_rate`, `n_speakers` and `style_dim`. An ONNX
//! file is a protobuf `ModelProto`, so entries appended to its end are read as more
//! `metadata_props` (field 14): the copy is the pinned bytes plus those entries. The pinned
//! file is only read, so its checksum stays valid.
//!
//! On x86-64 the copy also carries session options for ONNX Runtime. Version 1.28.2 crashes
//! there on this model at its highest optimization level, the default: the pass that runs again
//! after the layout pass reads a new node that has no operator yet. sherpa-onnx cannot set the
//! level, but ONNX Runtime takes it from the model file when [`use_session_options`] ran.

use hushpen_core::kokoro::{RUN_MODEL_FILE, SAMPLE_RATE, SPEAKERS, STYLE_ROWS, STYLE_WIDTH};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The last bytes of a model searched for metadata: sherpa-onnx's exports write it after
/// the graph, at the end.
const TAIL: u64 = 64 * 1024;

/// Whether ONNX Runtime needs the options in [`session_options`] here.
const NEEDS_OPTIONS: bool = cfg!(target_arch = "x86_64");

/// Lets ONNX Runtime read session options from a model file. Call it before a thread starts.
pub fn use_session_options() {
    if NEEDS_OPTIONS {
        // SAFETY: the caller runs before any other thread, so nothing reads the environment.
        #[allow(unsafe_code)]
        unsafe {
            std::env::set_var("ORT_LOAD_CONFIG_FROM_MODEL", "1");
        }
    }
}

/// Every optimization except the pass that crashes. These options replace the ones sherpa-onnx
/// passes, so they name the threads too.
fn session_options(threads: i32) -> String {
    const ORT_ENABLE_LAYOUT: i32 = 3;
    format!(
        r#"{{"session_options":{{"intra_op_num_threads":{threads},"graph_optimization_level":{ORT_ENABLE_LAYOUT}}}}}"#
    )
}

/// The metadata the copy gets, as sherpa-onnx's own Kokoro v1.0 export has it.
fn metadata(options: Option<String>) -> Vec<u8> {
    let style_dim = format!("{STYLE_ROWS},1,{STYLE_WIDTH}");
    let entries = [
        ("sample_rate", SAMPLE_RATE.to_string()),
        ("version", "2".to_owned()),
        ("n_speakers", SPEAKERS.to_string()),
        ("style_dim", style_dim),
    ]
    .into_iter()
    .chain(options.map(|options| ("ort_config", options)));
    let mut out = Vec::new();
    for (key, value) in entries {
        let mut entry = Vec::new();
        field(1, key.as_bytes(), &mut entry);
        field(2, value.as_bytes(), &mut entry);
        field(14, &entry, &mut out);
    }
    out
}

/// One length-delimited protobuf field.
fn field(number: u32, data: &[u8], out: &mut Vec<u8>) {
    varint(u64::from(number << 3 | 2), out);
    varint(data.len() as u64, out);
    out.extend_from_slice(data);
}

fn varint(mut value: u64, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// The last `count` bytes of the file at `path`, or all of a shorter one.
fn tail(path: &Path, count: u64) -> std::io::Result<Vec<u8>> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(count)))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    Ok(tail)
}

/// Whether the end of the model at `path` already names `n_speakers`.
fn has_metadata(path: &Path) -> Result<bool, String> {
    let tail =
        tail(path, TAIL).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(tail.windows(10).any(|window| window == b"n_speakers"))
}

/// The file to load for the model at `source`: `source` itself when it has the metadata,
/// else [`RUN_MODEL_FILE`] next to it, written unless a copy with the same metadata that is
/// not older than `source` is there.
pub fn runnable(source: &Path, threads: i32) -> Result<PathBuf, String> {
    if has_metadata(source)? {
        return Ok(source.to_path_buf());
    }
    let extra = metadata(NEEDS_OPTIONS.then(|| session_options(threads)));
    let path = source.with_file_name(RUN_MODEL_FILE);
    let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let source_len = fs::metadata(source)
        .map_err(|error| format!("cannot read {}: {error}", source.display()))?
        .len();
    let fresh = fs::metadata(&path).is_ok_and(|meta| meta.len() == source_len + extra.len() as u64)
        && modified(&path) >= modified(source)
        && tail(&path, extra.len() as u64).is_ok_and(|tail| tail == extra);
    if fresh {
        return Ok(path);
    }
    let partial = path.with_extension("partial");
    let written = fs::copy(source, &partial).and_then(|_| {
        let mut file = fs::OpenOptions::new().append(true).open(&partial)?;
        file.write_all(&extra)?;
        file.sync_all()?;
        fs::rename(&partial, &path)
    });
    written.map_err(|error| {
        let _ = fs::remove_file(&partial);
        format!("cannot write {}: {error}", path.display())
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_without_metadata_gets_a_copy_with_it_and_keeps_its_own_bytes() {
        let dir = std::env::temp_dir().join(format!("hushpen-tts-model-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("model.int8.onnx");
        fs::write(&source, b"graph bytes").unwrap();

        let copy = runnable(&source, 2).unwrap();
        assert_eq!(copy, dir.join(RUN_MODEL_FILE));
        let bytes = fs::read(&copy).unwrap();
        assert!(bytes.starts_with(b"graph bytes"));
        // Field 14 of the first entry, then key 1 "sample_rate" and value 2 "24000".
        assert_eq!(&bytes[11..15], &[0x72, 20, 0x0a, 11]);
        assert!(metadata(None).ends_with(b"510,1,256"));
        assert!(bytes[11..].starts_with(&metadata(None)));
        assert_eq!(
            fs::read(&source).unwrap(),
            b"graph bytes",
            "the pin is only read"
        );
        let written = fs::metadata(&copy).unwrap().modified().unwrap();
        assert_eq!(runnable(&source, 2).unwrap(), copy);
        assert_eq!(
            fs::metadata(&copy).unwrap().modified().unwrap(),
            written,
            "kept"
        );

        // The thread count is in the file only where ONNX Runtime reads it from there.
        runnable(&source, 3).unwrap();
        let three = fs::read(&copy).unwrap();
        assert_eq!(three != bytes, NEEDS_OPTIONS);
        assert_eq!(
            three.ends_with(session_options(3).as_bytes()),
            NEEDS_OPTIONS
        );

        let tagged = dir.join("tagged.onnx");
        fs::write(&tagged, &bytes).unwrap();
        assert_eq!(
            runnable(&tagged, 2).unwrap(),
            tagged,
            "metadata already there"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_session_options_are_the_json_onnx_runtime_reads() {
        let options: serde_json::Value = serde_json::from_str(&session_options(4)).unwrap();
        assert_eq!(
            options,
            serde_json::json!({"session_options":
                {"intra_op_num_threads": 4, "graph_optimization_level": 3}})
        );
    }
}
