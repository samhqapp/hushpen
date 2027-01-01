//! The Mac Nano helper's derived files live as long as the installed GGUF.
use crate::model_files;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

pub fn folder(root: &Path) -> PathBuf {
    root.join("cache/nano")
}

fn copies(root: &Path) -> io::Result<impl Iterator<Item = io::Result<fs::DirEntry>>> {
    let entries = match fs::read_dir(folder(root)) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    Ok(entries.into_iter().flatten().filter(|item| {
        let Ok(entry) = item else { return true };
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name == "pipelines.metallib"
            || name == "nano_v1.mlmodelc"
            || name
                .strip_suffix(".ane_partial")
                .is_some_and(|pid| pid.parse::<u32>().is_ok())
            || (name.starts_with("nano_v") && name.ends_with(".packed"))
            || name
                .strip_suffix(".partial")
                .is_some_and(|pid| pid.parse::<u32>().is_ok())
    }))
}

fn entry_bytes(file: fs::DirEntry) -> u64 {
    match file.metadata() {
        Ok(meta) if meta.is_file() => meta.len(),
        Ok(meta) if meta.is_dir() => fs::read_dir(file.path())
            .into_iter()
            .flatten()
            .flatten()
            .map(entry_bytes)
            .sum(),
        _ => 0,
    }
}

pub fn bytes(root: &Path) -> u64 {
    copies(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(entry_bytes)
        .sum()
}

fn clear(root: &Path) -> io::Result<()> {
    for file in copies(root)? {
        let file = file?;
        let result = if file.file_type()?.is_dir() {
            fs::remove_dir_all(file.path())
        } else {
            fs::remove_file(file.path())
        };
        match result {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    let _ = fs::remove_dir(folder(root)); // Leave unrelated files alone.
    Ok(())
}

/// Unlinking the GGUF wakes every helper watching it. Each holds a shared lock
/// on that inode until exit, including while the background writer is running.
pub fn remove(root: &Path, model: &Path) -> io::Result<()> {
    if let Some(handle) = remove_after_exit(root, model)? {
        drop(handle); // Never wait for a helper on the Models UI thread.
    }
    Ok(())
}

fn remove_after_exit(root: &Path, model: &Path) -> io::Result<Option<std::thread::JoinHandle<()>>> {
    let file = match File::open(model) {
        Ok(file) => Some(file),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    model_files::remove(model)?;
    if let Some(file) = file {
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) => {
                let root = root.to_owned();
                let model = model.to_owned();
                return std::thread::Builder::new()
                    .spawn(move || {
                        let result = file.lock().and_then(|()| {
                            // A new download may already own this cache.
                            if model.try_exists()? {
                                return Ok(());
                            }
                            clear(&root)
                        });
                        if let Err(e) = result {
                            log::warn!("Could not remove the Nano cache: {e}");
                        }
                    })
                    .map(Some);
            }
        }
    }
    clear(root)?;
    Ok(None)
}

#[cfg(test)]
#[test]
fn deleting_nano_waits_for_the_writer_and_removes_finished_and_partial_copies() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let model = root.join("nano.gguf");
    fs::write(&model, b"model").unwrap();
    model_files::write_stamp(&model, "test").unwrap();
    let helper = File::open(&model).unwrap();
    helper.lock_shared().unwrap();
    let cache = folder(root);
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("nano_v1_test.packed"), b"packed").unwrap();
    fs::write(cache.join("pipelines.metallib"), b"gpu").unwrap();
    fs::write(cache.join("123.partial"), b"half").unwrap();
    fs::write(cache.join("other"), b"keep").unwrap();
    for name in ["nano_v1.mlmodelc", "123.ane_partial"] {
        let dir = cache.join(name).join("weights");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("weight.bin"), b"test").unwrap();
    }
    assert_eq!(bytes(root), 21);
    let cleanup = remove_after_exit(root, &model).unwrap().unwrap();
    assert!(!model.exists() && !model_files::stamp_path(&model).exists());
    assert_eq!(bytes(root), 21);
    fs::write(cache.join("456.partial"), b"last write").unwrap();
    drop(helper);
    cleanup.join().unwrap();
    assert_eq!(bytes(root), 0);
    assert_eq!(fs::read(cache.join("other")).unwrap(), b"keep");
}
