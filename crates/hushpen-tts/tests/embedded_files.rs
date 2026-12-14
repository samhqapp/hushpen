//! Every file pulled in with `include_bytes!` or `include_str!` must be tracked by git,
//! or a clean checkout (the release build) fails to compile while local builds pass.

use std::path::{Path, PathBuf};
use std::process::Command;

fn embedded_paths(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            embedded_paths(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            for macro_name in ["include_bytes!(\"", "include_str!(\""] {
                for part in text.split(macro_name).skip(1) {
                    let rel = part.split('"').next().unwrap();
                    out.push(path.parent().unwrap().join(rel));
                }
            }
        }
    }
}

fn untracked(files: &[PathBuf]) -> Vec<String> {
    files
        .iter()
        .filter(|f| {
            !Command::new("git")
                .args(["ls-files", "--error-unmatch"])
                .arg(f)
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .output()
                .map(|o| o.status.success())
                .unwrap_or(true) // no git (source tarball): nothing to check
        })
        .map(|f| f.display().to_string())
        .collect()
}

#[test]
fn every_embedded_file_is_tracked_by_git() {
    let mut files = Vec::new();
    embedded_paths(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(
        files.len() >= 4,
        "found only {} embedded files",
        files.len()
    );
    let missing = untracked(&files);
    assert!(
        missing.is_empty(),
        "these embedded files are not in git, so a clean checkout cannot build. \
         `git add` them, and add a `!path` line to .gitignore if a pattern hides them:\n{}",
        missing.join("\n")
    );
}

#[test]
fn untracked_file_is_reported() {
    let ghost = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/not-in-git.bin");
    assert_eq!(untracked(&[ghost]).len(), 1);
}
