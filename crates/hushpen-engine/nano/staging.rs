use std::{fs, io, path::Path};

// Cargo reuses the profile directory across SDK changes. The packager discovers
// this optional binary by name, so never leave an incompatible copy behind.
pub fn remove_stale_helper(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
#[test]
fn older_sdk_removes_a_previous_helper() {
    let dir = tempfile::tempdir().unwrap();
    let helper = dir.path().join("hushpen_nano");
    fs::write(&helper, b"old").unwrap();
    remove_stale_helper(&helper).unwrap();
    assert!(!helper.exists());
    remove_stale_helper(&helper).unwrap();
}
