//! The few-colors rule, enforced on the view code: the accent token reaches the screen only
//! through the default button (and the link-style plain button), a switch that is on, a slider,
//! and the specific affordances listed below. Status tokens mark status words and the listed
//! status icons. No control draws a focus ring: keyboard focus is a fill (D-32), so the accent
//! never shows focus.

use std::fs;
use std::path::{Path, PathBuf};

/// Where a token may be used: a file under `src`, the function that holds the use, the token.
const ALLOWED: [(&str, &str, &str); 53] = [
    // A drop target and the files on it, while files are dragged over the window.
    ("files/drop.rs", "target", "accent"),
    ("files/drop.rs", "fan", "accent"),
    // Talk back: Play, how much of a text was heard, the voice in use, and the sentence you hear.
    ("read_aloud/page.rs", "recent_row", "accent"),
    ("read_aloud/page.rs", "play", "accent"),
    ("read_aloud/page.rs", "voice_row", "accent"),
    ("read_aloud/reader.rs", "sentence_mark", "accent"),
    // The default button fills with it; the plain button is a link and takes it for text.
    ("ui/controls.rs", "push_button", "accent"),
    // The track of a switch that is on, and the filled part of a slider.
    ("ui/controls.rs", "switch", "accent"),
    ("ui/controls.rs", "slider_frame", "accent"),
    // Status words: Ready, Failed. The warning token also colors the attention icon.
    ("ui/rows.rs", "notice_row", "error"),
    ("agents_page/panel.rs", "talk", "error"),
    ("dictation/panel.rs", "status_tone", "success"),
    ("dictation/panel.rs", "status_tone", "error"),
    ("import/panel.rs", "status_of", "success"),
    ("import/panel.rs", "status_of", "error"),
    ("models/panel.rs", "state_word", "error"),
    // A ready device in the Models device menu, and the Loaded, Failed, and Could not load
    // words of the In memory group.
    ("models/panel.rs", "device_picker", "success"),
    ("devices/server.rs", "part_row", "success"),
    ("devices/server.rs", "part_row", "error"),
    ("devices/server.rs", "keep_row", "error"),
    (
        "onboarding/panel/permissions.rs",
        "permission_row",
        "success",
    ),
    (
        "onboarding/panel/permissions.rs",
        "permission_row",
        "warning",
    ),
    // What the last update check found on About; a failed check is a status word.
    ("about/panel.rs", "update_status", "error"),
    // The status word of a device, and a failed step of a server setup.
    ("devices/panel.rs", "reading", "success"),
    ("devices/panel.rs", "reading", "error"),
    // The same words for online cleanup: Ready, or Not set up.
    ("devices/panel.rs", "online_reading", "success"),
    ("devices/panel.rs", "online_reading", "error"),
    // Ready for This computer, and Ready or Not set up for an endpoint.
    ("devices/panel.rs", "route_row", "success"),
    ("devices/panel.rs", "this_computer_row", "success"),
    ("devices/endpoint.rs", "reading", "success"),
    ("devices/endpoint.rs", "reading", "error"),
    // The Devices drag preview outline and the highlight of a valid drop target.
    ("devices/panel.rs", "render", "accent"),
    ("devices/panel.rs", "route_section", "accent"),
    ("devices/add.rs", "steps", "error"),
    // Progress and data: a file's progress ring, the Home
    // activity map, and the blue accuracy dots of a model row.
    ("import/panel.rs", "item_row", "accent"),
    ("home.rs", "map", "accent"),
    ("models/panel.rs", "meters", "accent"),
    ("models/table.rs", "dots", "accent"),
    // The model helper: the liquid in the time bar, and the row of the best model with its button.
    ("models/talk_bar.rs", "render", "accent"),
    ("models/table.rs", "best_fill", "accent"),
    ("models/table.rs", "slot", "accent"),
    // The "In use" word of a model.
    ("models/table.rs", "in_use", "success"),
    // The "Show all" link of Home's Recent list, and the check a copied row shows for a moment.
    ("home.rs", "recent_list", "accent"),
    ("home.rs", "recent_row", "success"),
    // The active Cleanup profile's check.
    ("settings/panel/cleanup.rs", "profile_line", "accent"),
    // The chosen option of a menu whose options say what they can do: a soft fill and the check.
    ("ui/menu.rs", "tall_option", "accent"),
    ("ui/menu.rs", "option_row", "accent"),
    // A step of the path in Settings that cannot work.
    ("settings/panel/path.rs", "render", "error"),
    ("settings/panel/path.rs", "tile", "error"),
    ("settings/panel/path.rs", "mark", "error"),
    // The caret in the small screen, and the text the example shows as the result.
    ("settings/panel/screen.rs", "document", "accent"),
    ("settings/panel/example.rs", "example", "accent"),
    // The row a search opened, tinted for a moment.
    ("settings/panel.rs", "flash", "accent"),
];

const TOKENS: [&str; 4] = ["accent", "success", "warning", "error"];

pub(crate) fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read the source folder").flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" {
                sources(&path, found);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && name != "theme.rs" {
            found.push(path);
        }
    }
}

pub(crate) fn function_name(line: &str) -> Option<String> {
    let rest = line.trim_start();
    // A visibility such as `pub` or `pub(super)` comes before the `fn`.
    let rest = match rest.strip_prefix("pub") {
        Some(after) if after.starts_with('(') => after.split_once(") ")?.1,
        Some(after) => after.strip_prefix(' ')?,
        None => rest,
    };
    let rest = rest.strip_prefix("fn ")?;
    Some(
        rest.chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect(),
    )
}

/// Every use of a palette token in the view code as `(file, function, token, line)`.
fn uses() -> Vec<(String, String, &'static str, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut found = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .expect("under src")
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&file).expect("read a source file");
        let mut current = String::new();
        for line in text.lines() {
            if let Some(name) = function_name(line) {
                current = name;
            }
            let code = line.split("//").next().unwrap_or("");
            for token in TOKENS {
                if code.contains(&format!("palette.{token}")) {
                    found.push((relative.clone(), current.clone(), token, line.to_owned()));
                }
            }
        }
    }
    found
}

fn allowed(file: &str, function: &str, token: &str) -> bool {
    ALLOWED
        .iter()
        .any(|(f, n, t)| *f == file && *n == function && *t == token)
}

#[test]
fn the_accent_and_status_colors_reach_the_screen_only_through_the_allowed_parts() {
    let found = uses();
    assert!(found.len() > 15, "the scan found only {} uses", found.len());
    let stray: Vec<String> = found
        .iter()
        .filter(|(file, function, token, _)| !allowed(file, function, token))
        .map(|(file, function, token, line)| {
            format!("{file} {function}: palette.{token} in `{}`", line.trim())
        })
        .collect();
    assert!(
        stray.is_empty(),
        "a color token is used outside its allowed parts:\n{}",
        stray.join("\n")
    );
}

/// Whether a source line styles keyboard focus with a stroke, which D-32 forbids.
fn draws_a_focus_ring(line: &str) -> bool {
    let focus = ["focus_visible(", ".focus(", "in_focus("];
    focus.iter().any(|style| line.contains(style))
        && (line.contains("border") || line.contains("outline"))
}

#[test]
fn a_focus_ring_is_caught() {
    assert!(draws_a_focus_ring(
        ".focus_visible(move |style| style.border_color(ring))"
    ));
    assert!(!draws_a_focus_ring(
        ".focus_visible(move |style| style.bg(palette.focus()))"
    ));
}

#[test]
fn no_control_draws_a_focus_ring() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    for file in files {
        if file.ends_with("token_use.rs") {
            continue;
        }
        let text = fs::read_to_string(&file).expect("read a source file");
        for line in text.lines() {
            assert!(
                !draws_a_focus_ring(line),
                "{} draws a focus ring in `{}`; show focus with a fill such as \
                 palette.focus() or palette.hover() (D-32)",
                file.display(),
                line.trim()
            );
        }
    }
}

#[test]
fn every_allowed_use_still_exists() {
    let found = uses();
    for (file, function, token) in ALLOWED {
        assert!(
            found
                .iter()
                .any(|(f, n, t, _)| f == file && n == function && *t == token),
            "{file} {function} no longer uses palette.{token}; remove it from the allowed list"
        );
    }
}

#[test]
fn no_view_names_a_status_color_by_hex() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    for file in files {
        let relative = file.strip_prefix(&root).expect("under src");
        if relative.starts_with("flow_bar") || relative.ends_with("token_use.rs") {
            continue;
        }
        let text = fs::read_to_string(&file).expect("read a source file");
        for color in [
            "30D158", "34C759", "FF9F0A", "FF9500", "FF453A", "FF3B30", "0A84FF", "007AFF",
        ] {
            assert!(
                !text.to_uppercase().contains(color),
                "{} holds the color {color}; read it from the palette",
                relative.display()
            );
        }
    }
}
