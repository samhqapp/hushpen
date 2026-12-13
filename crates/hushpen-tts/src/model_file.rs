//! The Kokoro model file sherpa-onnx loads. The pinned weights carry no metadata, and
//! sherpa-onnx stops the process without `sample_rate`, `n_speakers` and `style_dim`. An ONNX
//! file is a protobuf `ModelProto`, so entries appended to its end are read as more
//! `metadata_props` (field 14): the copy is the pinned bytes plus those entries. The pinned
//! file is only read, so its checksum stays valid.

use hushpen_core::kokoro::{RUN_MODEL_FILE, SAMPLE_RATE, SPEAKERS, STYLE_ROWS, STYLE_WIDTH};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The last bytes of a model searched for metadata: sherpa-onnx's exports write it after
/// the graph, at the end.
const TAIL: u64 = 64 * 1024;

/// The metadata the copy gets, as sherpa-onnx's own Kokoro v1.0 export has it.
fn metadata() -> Vec<u8> {
    let style_dim = format!("{STYLE_ROWS},1,{STYLE_WIDTH}");
    let entries = [
        ("sample_rate", SAMPLE_RATE.to_string()),
        ("version", "2".to_owned()),
        ("n_speakers", SPEAKERS.to_string()),
        ("style_dim", style_dim),
    ];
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

/// Whether the end of the model at `path` already names `n_speakers`.
fn has_metadata(path: &Path) -> Result<bool, String> {
    let read = |error: std::io::Error| format!("cannot read {}: {error}", path.display());
    let mut file = fs::File::open(path).map_err(read)?;
    let len = file.metadata().map_err(read)?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL)))
        .map_err(read)?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).map_err(read)?;
    Ok(tail.windows(10).any(|window| window == b"n_speakers"))
}

/// The file to load for the model at `source`: `source` itself when it has the metadata,
/// else [`RUN_MODEL_FILE`] next to it, written unless a copy of the right size that is not
/// older than `source` is there.
pub fn runnable(source: &Path) -> Result<PathBuf, String> {
    if has_metadata(source)? {
        return Ok(source.to_path_buf());
    }
    let extra = metadata();
    let path = source.with_file_name(RUN_MODEL_FILE);
    let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let source_len = fs::metadata(source)
        .map_err(|error| format!("cannot read {}: {error}", source.display()))?
        .len();
    let fresh = fs::metadata(&path).is_ok_and(|meta| meta.len() == source_len + extra.len() as u64)
        && modified(&path) >= modified(source);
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

        let copy = runnable(&source).unwrap();
        assert_eq!(copy, dir.join(RUN_MODEL_FILE));
        let bytes = fs::read(&copy).unwrap();
        assert!(bytes.starts_with(b"graph bytes"));
        // Field 14 of the first entry, then key 1 "sample_rate" and value 2 "24000".
        assert_eq!(&bytes[11..15], &[0x72, 20, 0x0a, 11]);
        assert!(bytes.ends_with(b"510,1,256"));
        assert_eq!(
            fs::read(&source).unwrap(),
            b"graph bytes",
            "the pin is only read"
        );
        let written = fs::metadata(&copy).unwrap().modified().unwrap();
        assert_eq!(runnable(&source).unwrap(), copy);
        assert_eq!(
            fs::metadata(&copy).unwrap().modified().unwrap(),
            written,
            "kept"
        );

        let tagged = dir.join("tagged.onnx");
        fs::write(&tagged, &bytes).unwrap();
        assert_eq!(runnable(&tagged).unwrap(), tagged, "metadata already there");
        let _ = fs::remove_dir_all(&dir);
    }
}
