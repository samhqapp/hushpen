use hushpen_store::model_files::hex;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const VERSION: &str = "2";
const TEXT: &str = include_str!("../../agents/SKILL.md");
/// The skill of one agent. It names the agent in each command, so the list of requests can say who
/// asked. Several agents read the shared folder, so there each fills in its own name.
fn text(agent: &str) -> String {
    if agent == "Shared" {
        return TEXT.replace("{agent}", "YOUR NAME").replace(
            "{name_note}",
            "Put the name of the tool you run in, such as Codex, in place of YOUR NAME. ",
        );
    }
    TEXT.replace("{agent}", agent).replace("{name_note}", "")
}
const REVIEW: &str =
    "This skill has local changes. Review it manually before replacing or removing it.";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillState {
    Missing,
    Current,
    Outdated,
    Modified,
}
pub struct Skill {
    pub name: &'static str,
    pub state: SkillState,
}

fn folders() -> impl Iterator<Item = (&'static str, PathBuf)> {
    std::env::home_dir().into_iter().flat_map(folders_in)
}
fn folders_in(home: PathBuf) -> impl Iterator<Item = (&'static str, PathBuf)> {
    let mut seen = std::collections::HashSet::new();
    [
        ("Shared", ".agents"),
        ("Claude Code", ".claude"),
        ("Codex", ".codex"),
        ("Cursor", ".cursor"),
    ]
    .into_iter()
    .filter_map(move |(name, dir)| {
        let root = home.join(dir);
        if name != "Shared" && !root.is_dir() {
            return None;
        }
        let skills = root.join("skills");
        let actual = skills
            .canonicalize()
            .unwrap_or_else(|_| root.canonicalize().unwrap_or(root).join("skills"));
        seen.insert(actual.clone())
            .then(|| (name, actual.join("hushpen")))
    })
}
#[cfg(all(test, unix))]
#[test]
fn agents_linked_parents_show_once() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join(".agents/skills")).unwrap();
    fs::create_dir_all(root.join(".claude")).unwrap();
    std::os::unix::fs::symlink(root.join(".agents/skills"), root.join(".claude/skills")).unwrap();
    assert_eq!(
        folders_in(root.into())
            .map(|(name, _)| name)
            .collect::<Vec<_>>(),
        ["Shared"]
    );
}
fn state(dir: &Path, text: &str) -> SkillState {
    use SkillState::*;
    let path = dir.join("SKILL.md");
    if dir.is_symlink() || path.is_symlink() {
        return Modified;
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Missing,
        Err(_) => return Modified,
    };
    if bytes == text.as_bytes() {
        return Current;
    }
    if fs::read_to_string(dir.join(".hushpen_sha256")).ok() == Some(hex(&Sha256::digest(bytes))) {
        Outdated
    } else {
        Modified
    }
}
pub fn skills() -> Vec<Skill> {
    folders()
        .map(|(name, dir)| Skill {
            name,
            state: state(&dir, &text(name)),
        })
        .collect()
}
fn target(name: &str) -> Result<PathBuf, String> {
    folders()
        .find(|(n, _)| *n == name)
        .map(|(_, d)| d)
        .ok_or("Agent folder not found.".into())
}
pub fn install(name: &str) -> Result<(), String> {
    change(&target(name)?, &text(name), true)
}
pub fn remove(name: &str) -> Result<(), String> {
    change(&target(name)?, &text(name), false)
}
fn change(dir: &Path, text: &str, install: bool) -> Result<(), String> {
    let path = dir.join("SKILL.md");
    let digest = dir.join(".hushpen_sha256");
    let before = state(dir, text);
    if before == SkillState::Modified {
        return Err(REVIEW.into());
    }
    let error = |e: std::io::Error| e.to_string();
    if !install {
        if before != SkillState::Missing {
            fs::remove_file(path).map_err(error)?;
            let _ = fs::remove_file(digest);
            let _ = fs::remove_dir(dir);
        }
        return Ok(());
    }
    fs::create_dir_all(dir).map_err(error)?;
    if before == SkillState::Missing {
        fs::File::create_new(path)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .map_err(error)?;
    } else if before == SkillState::Outdated {
        hushpen_store::atomic::write(&path, text.as_bytes()).map_err(|e| e.to_string())?;
    }
    hushpen_store::atomic::write(&digest, hex(&Sha256::digest(text)).as_bytes())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
#[test]
fn agents_skill_preserves_edits() {
    use SkillState::*;
    let new = text("Claude Code");
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hushpen");
    assert_eq!(state(&dir, &new), Missing);
    change(&dir, &new, true).unwrap();
    assert_eq!(state(&dir, &new), Current);
    assert!(TEXT.contains(&format!("version: \"{VERSION}\"")));
    fs::write(dir.join("SKILL.md"), "edited").unwrap();
    assert_eq!(state(&dir, &new), Modified);
    assert!(change(&dir, &new, true).is_err());
    assert!(change(&dir, &new, false).is_err());
    assert_eq!(fs::read_to_string(dir.join("SKILL.md")).unwrap(), "edited");
    fs::write(dir.join(".hushpen_sha256"), hex(&Sha256::digest("edited"))).unwrap();
    assert_eq!(state(&dir, &new), Outdated);
    change(&dir, &new, true).unwrap();
    change(&dir, &new, false).unwrap();
    assert_eq!(state(&dir, &new), Missing);
}

#[cfg(test)]
#[test]
fn agents_skill_names_its_agent() {
    for agent in ["Claude Code", "Codex", "Cursor"] {
        let text = text(agent);
        assert_eq!(text.matches(&format!("--agent \"{agent}\"")).count(), 5);
        assert!(!text.contains(['{', '}']) && !text.contains("YOUR NAME"));
    }
    let shared = text("Shared");
    assert!(shared.contains("in place of YOUR NAME") && !shared.contains(['{', '}']));
    // A skill of an older version is replaced, and one for another agent is no edit.
    let tmp = tempfile::tempdir().unwrap();
    change(tmp.path(), &shared, true).unwrap();
    assert_eq!(state(tmp.path(), &text("Codex")), SkillState::Outdated);
}
