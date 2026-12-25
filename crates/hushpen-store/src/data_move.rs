//! Moving the data folder. The user picks a folder that is empty or already
//! carries our marker; the move copies everything, verifies count, sizes, and
//! the hashes of the two files the app cannot rebuild, writes the pointer in
//! the default folder, and only then clears the old folder. On Windows the restart helper
//! clears it after the old process closes its database and log. A failure before
//! the pointer write changes nothing; the old folder is never deleted without
//! a verified copy.

use crate::data_dir::{self, MARKER_NAME};
use crate::{Error, Result, atomic, time};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// What a running move shares with the window: the bytes to copy and copied, and the Stop
/// button. A stop takes effect while files are copied, not after the pointer has moved.
#[derive(Debug, Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub copied: AtomicU64,
    pub cancel: AtomicBool,
}

/// What a finished move copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub files: u64,
    pub bytes: u64,
}

/// Top-level entries that never cross: the pointer, the runtime folder, and
/// the marker (the target keeps its own).
fn skipped_top(name: &str) -> bool {
    name == "location.json" || name == MARKER_NAME || name == "run"
}

/// SQLite journals stay behind at any depth; the app checkpoints first.
fn is_journal(name: &str) -> bool {
    name.ends_with(".db-wal") || name.ends_with(".db-shm")
}

/// Moves the data folder from `current` to `target`, recording the pointer in
/// `default`. `target` must be empty or hold our marker; `default` is where
/// `location.json` lives.
pub fn move_data(current: &Path, target: &Path, default: &Path) -> Result<Report> {
    move_data_watched(current, target, default, &Progress::default())
}

/// [`move_data`] with a progress that another thread reads and can cancel.
pub fn move_data_watched(
    current: &Path,
    target: &Path,
    default: &Path,
    progress: &Progress,
) -> Result<Report> {
    let current = absolutize(current)?;
    let target = absolutize(target)?;
    let default = absolutize(default)?;
    guard_target(&current, &target)?;
    let kept = pre_existing(&target)?;
    let (mut files, mut bytes) = (0, 0);
    count_tree(&current, &current, &mut files, &mut bytes)?;
    progress.total.store(bytes, Ordering::Relaxed);
    match copy_verify_point(&current, &target, &default, progress) {
        Ok(report) => {
            #[cfg(not(target_os = "windows"))]
            clear_old(&current, &default)?;
            Ok(report)
        }
        Err(error) => {
            clean_target(&current, &target, &kept);
            Err(error)
        }
    }
}

/// Finishes a verified Windows move after the old process has closed its files.
pub fn finish_move_cleanup(current: &Path, target: &Path, default: &Path) -> Result<()> {
    let current = absolutize(current)?;
    let target = absolutize(target)?;
    let default = absolutize(default)?;
    if target.starts_with(&current) || current.starts_with(&target) {
        return Err(Error::MoveFailed(
            "the old and new data folders overlap".into(),
        ));
    }
    marker_check(&current)?;
    marker_check(&target)?;
    if absolutize(&data_dir::effective(&default)?)? != target {
        return Err(Error::MoveFailed(
            "the data folder pointer changed before cleanup".into(),
        ));
    }
    clear_old(&current, &default)
}

/// Keeps the source active when a Windows restart helper did not become ready.
pub fn cancel_move_restart(current: &Path, target: &Path, default: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let current = absolutize(current)?;
        let target = absolutize(target)?;
        let default = absolutize(default)?;
        marker_check(&current)?;
        marker_check(&target)?;
        if absolutize(&data_dir::effective(&default)?)? != target {
            return Err(Error::MoveFailed(
                "the data folder pointer changed before restart".into(),
            ));
        }
        point(&default, &current)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (current, target, default);
        Ok(())
    }
}

fn copy_verify_point(
    current: &Path,
    target: &Path,
    default: &Path,
    progress: &Progress,
) -> Result<Report> {
    fs::create_dir_all(target).map_err(|e| failed(target, "could not create the folder", e))?;
    let report = copy_tree(current, target, progress)?;
    ensure_marker(target)?;
    verify(current, target, &report)?;
    // The last chance to stop: after the pointer write the new folder is in use.
    stop_if_cancelled(progress)?;
    point(default, target)
        .map_err(|e| Error::MoveFailed(format!("could not write the pointer: {e}")))?;
    Ok(report)
}

/// Writes the pointer into the default folder: the absolute target, or no
/// pointer at all when the move comes back to the default.
fn point(default: &Path, target: &Path) -> Result<()> {
    match target == default {
        true => data_dir::write_location(default, None),
        false => data_dir::write_location(default, Some(target)),
    }
}

fn absolutize(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(Error::MoveFailed(format!(
            "{} is not an absolute path",
            path.display()
        )));
    }
    // Canonicalize what exists so the overlap checks survive `..` and links.
    Ok(match fs::canonicalize(path) {
        Ok(real) => real,
        Err(_) => match path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            Some(parent) => fs::canonicalize(parent)
                .map(|parent| parent.join(path.file_name().unwrap_or_default()))
                .unwrap_or_else(|_| path.to_path_buf()),
            None => path.to_path_buf(),
        },
    })
}

fn guard_target(current: &Path, target: &Path) -> Result<()> {
    if target == current || target.starts_with(current) || current.starts_with(target) {
        return Err(Error::MoveFailed(format!(
            "{} and {} overlap",
            current.display(),
            target.display()
        )));
    }
    if !target.exists() {
        return Ok(());
    }
    if !target.is_dir() {
        return Err(Error::MoveFailed(format!(
            "{} is not a folder",
            target.display()
        )));
    }
    // Empty is fine, and so are the two files the move machinery owns: our
    // marker and the pointer (a move back to the default folder meets both).
    let entries: Vec<_> = list(target)?.iter().map(fs::DirEntry::file_name).collect();
    if entries
        .iter()
        .any(|name| name != MARKER_NAME && name != "location.json")
    {
        return Err(Error::MoveFailed(format!(
            "{} is not empty; pick an empty folder",
            target.display()
        )));
    }
    match entries.iter().any(|name| name == MARKER_NAME) {
        true => marker_check(target),
        false => Ok(()),
    }
}

fn marker_check(target: &Path) -> Result<()> {
    let bytes = fs::read(target.join(MARKER_NAME))
        .map_err(|e| failed(target, "could not read the marker", e))?;
    match parse_product(&bytes) {
        Some(product) if product == "hushpen" => Ok(()),
        _ => Err(Error::ForeignDataFolder(target.to_path_buf())),
    }
}

fn parse_product(bytes: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    Some(value.get("product")?.as_str()?.to_string())
}

/// Every entry of a folder, or an error. An entry the system could not read must stop the move:
/// skipped, it would be missing from the copy and from the check, and then be deleted.
fn list(dir: &Path) -> Result<Vec<fs::DirEntry>> {
    fs::read_dir(dir)
        .and_then(Iterator::collect)
        .map_err(|e| failed(dir, "could not read the folder", e))
}

fn pre_existing(target: &Path) -> Result<BTreeSet<std::ffi::OsString>> {
    if !target.exists() {
        return Ok(BTreeSet::new());
    }
    Ok(list(target)?.iter().map(fs::DirEntry::file_name).collect())
}

fn copy_tree(from: &Path, to: &Path, progress: &Progress) -> Result<Report> {
    let mut report = Report { files: 0, bytes: 0 };
    copy_into(from, from, to, &mut report, progress)?;
    Ok(report)
}

fn stop_if_cancelled(progress: &Progress) -> Result<()> {
    match progress.cancel.load(Ordering::Relaxed) {
        true => Err(Error::MoveFailed("the move was stopped".into())),
        false => Ok(()),
    }
}

/// A file above this size is copied in chunks, so the progress moves and Stop works inside it.
const CHUNKED_FROM: u64 = 8 * 1024 * 1024;

/// [`fs::copy`] that reports and can be stopped. Small files keep `fs::copy`, which clones
/// on filesystems that can.
fn copy_file(from: &Path, to: &Path, progress: &Progress) -> std::io::Result<u64> {
    let source = fs::metadata(from)?;
    if source.len() < CHUNKED_FROM {
        let bytes = fs::copy(from, to)?;
        progress.copied.fetch_add(bytes, Ordering::Relaxed);
        return Ok(bytes);
    }
    let mut reader = fs::File::open(from)?;
    let mut writer = fs::File::create(to)?;
    writer.set_permissions(source.permissions())?;
    let mut buffer = vec![0; 1024 * 1024];
    let mut bytes = 0;
    loop {
        if progress.cancel.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("the move was stopped"));
        }
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(bytes);
        }
        writer.write_all(&buffer[..read])?;
        bytes += read as u64;
        progress.copied.fetch_add(read as u64, Ordering::Relaxed);
    }
}

fn copy_into(
    dir: &Path,
    root: &Path,
    target_root: &Path,
    report: &mut Report,
    progress: &Progress,
) -> Result<()> {
    for entry in list(dir)? {
        stop_if_cancelled(progress)?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        if is_journal(&name) || (rel.components().count() == 1 && skipped_top(&name)) {
            continue;
        }
        let dest = target_root.join(&rel);
        let kind = entry
            .file_type()
            .map_err(|e| failed(&path, "stat failed", e))?;
        if kind.is_dir() {
            fs::create_dir_all(&dest).map_err(|e| failed(&dest, "could not create", e))?;
            copy_into(&path, root, target_root, report, progress)?;
        } else {
            // fs::copy follows links, so a dangling link stops the move here.
            #[cfg(target_os = "windows")]
            let copied = if rel == Path::new("config/secrets.json") {
                data_dir::windows::copy_private(&path, &dest)
            } else {
                copy_file(&path, &dest, progress)
            };
            #[cfg(not(target_os = "windows"))]
            let copied = copy_file(&path, &dest, progress);
            let bytes = copied.map_err(|e| failed(&path, "could not copy", e))?;
            report.files += 1;
            report.bytes += bytes;
        }
    }
    Ok(())
}

fn ensure_marker(target: &Path) -> Result<()> {
    let path = target.join(MARKER_NAME);
    if path.exists() {
        return Ok(());
    }
    let marker = serde_json::json!({
        "product": "hushpen",
        "created": time::iso_seconds(time::now_unix_ms()),
    });
    atomic::write(&path, marker.to_string().as_bytes())
}

/// Count and bytes must match; the two files the app cannot rebuild
/// (settings and the history database) must hash the same.
fn verify(current: &Path, target: &Path, report: &Report) -> Result<()> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    count_tree(target, target, &mut files, &mut bytes)?;
    if files != report.files || bytes != report.bytes {
        return Err(Error::MoveFailed(format!(
            "the copy in {} does not match: {} files and {} bytes against {} and {}",
            target.display(),
            files,
            bytes,
            report.files,
            report.bytes
        )));
    }
    for rel in ["config/settings.json", "history/history.db"] {
        let source = current.join(rel);
        if source.is_file() {
            hash_pair(&source, &target.join(rel))?;
        }
    }
    Ok(())
}

fn count_tree(dir: &Path, root: &Path, files: &mut u64, bytes: &mut u64) -> Result<()> {
    for entry in list(dir)? {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_journal(&name) || (dir == root && skipped_top(&name)) {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|e| failed(&path, "stat failed", e))?;
        if kind.is_dir() {
            count_tree(&path, root, files, bytes)?;
        } else if kind.is_file() {
            *files += 1;
            *bytes += entry
                .metadata()
                .map_err(|e| failed(&path, "stat failed", e))?
                .len();
        }
    }
    Ok(())
}

fn hash_pair(source: &Path, copied: &Path) -> Result<()> {
    if hash(source)? != hash(copied)? {
        return Err(Error::MoveFailed(format!(
            "{} does not match its copy",
            copied.display()
        )));
    }
    Ok(())
}

fn hash(path: &Path) -> Result<[u8; 32]> {
    let bytes = fs::read(path).map_err(|e| failed(path, "could not read", e))?;
    Ok(Sha256::digest(&bytes).into())
}

/// Removes what the move copied into `target`: the names that `current` holds and the marker.
/// What was there before stays, and so does anything another program wrote there meanwhile.
fn clean_target(current: &Path, target: &Path, kept: &BTreeSet<std::ffi::OsString>) {
    if let Ok(entries) = fs::read_dir(current) {
        let copied = entries
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.file_name())
            .chain([MARKER_NAME.into()]);
        for name in copied {
            if kept.contains(&name) {
                continue;
            }
            let path = target.join(name);
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// Clears the old folder after the copy verified and the pointer moved. The
/// pointer file itself stays when the old folder is the default folder.
fn clear_old(current: &Path, default: &Path) -> Result<()> {
    let keep_pointer = current == default;
    let entries =
        fs::read_dir(current).map_err(|e| failed(current, "could not read the old folder", e))?;
    for entry in entries.filter_map(std::result::Result::ok) {
        if keep_pointer && entry.file_name() == "location.json" {
            continue;
        }
        #[cfg(target_os = "windows")]
        if entry.file_name() == MARKER_NAME {
            continue;
        }
        let path = entry.path();
        let outcome = match path.is_dir() {
            true => fs::remove_dir_all(&path),
            false => fs::remove_file(&path),
        };
        if let Err(error) = outcome {
            #[cfg(not(target_os = "windows"))]
            restore_pointer(current, default);
            return Err(failed(&path, "could not clear the old folder", error));
        }
    }
    #[cfg(target_os = "windows")]
    fs::remove_file(current.join(MARKER_NAME))
        .map_err(|error| failed(current, "could not remove the old marker", error))?;
    Ok(())
}

/// A delete failure after the pointer moved puts the pointer back, so the
/// data is duplicated instead of stranded.
#[cfg(not(target_os = "windows"))]
fn restore_pointer(current: &Path, default: &Path) {
    let result = match current == default {
        // The old folder is the default, so nothing pointed away before.
        true => data_dir::write_location(default, None),
        false => data_dir::write_location(default, Some(current)),
    };
    if let Err(error) = result {
        log::error!("could not restore the data folder pointer: {error}");
    }
}

fn failed(path: &Path, step: &str, error: impl std::fmt::Display) -> Error {
    Error::MoveFailed(format!("{}: {step}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning_up_a_failed_move_keeps_files_that_another_program_wrote() {
        let tmp = tempfile::tempdir().unwrap();
        let (current, target) = (tmp.path().join("current"), tmp.path().join("target"));
        for path in [
            current.join("history/history.db"),
            target.join("history/history.db"),
            target.join(MARKER_NAME),
            target.join("photo.jpg"),
        ] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        clean_target(&current, &target, &BTreeSet::new());
        assert_eq!(pre_existing(&target).unwrap(), ["photo.jpg".into()].into());
    }

    #[test]
    fn a_move_reports_its_bytes_and_a_stopped_one_leaves_the_old_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let (current, target, default) = (
            tmp.path().join("current"),
            tmp.path().join("target"),
            tmp.path().join("default"),
        );
        fs::create_dir_all(current.join("models")).unwrap();
        fs::create_dir_all(&default).unwrap();
        let size = CHUNKED_FROM + 7;
        fs::write(current.join("models/big.bin"), vec![1u8; size as usize]).unwrap();
        ensure_marker(&current).unwrap();

        let stopped = Progress::default();
        stopped.cancel.store(true, Ordering::Relaxed);
        assert!(move_data_watched(&current, &target, &default, &stopped).is_err());
        assert!(current.join("models/big.bin").is_file());
        assert!(!target.join("models").exists());
        assert!(!default.join("location.json").exists());

        let progress = Progress::default();
        move_data_watched(&current, &target, &default, &progress).unwrap();
        assert_eq!(progress.copied.load(Ordering::Relaxed), size);
        assert_eq!(progress.total.load(Ordering::Relaxed), size);
        assert_eq!(
            fs::metadata(target.join("models/big.bin")).unwrap().len(),
            size
        );
    }
}
