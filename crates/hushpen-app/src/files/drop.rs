//! The drop area every page of the window shares. It shows while files are dragged over the window
//! and says in one line what a drop does with them.

use crate::hook;
use crate::import::{is_media, is_video};
use crate::motion;
use crate::theme::{self, HEADING, Palette, StyledType as _, radius, size, space};
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, ExternalPaths, InteractiveElement, IntoElement, ParentElement as _,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Transformation, Window, div, px,
    radians, relative, svg,
};
use std::path::{Path, PathBuf};

/// The most letters of a file name the line shows.
const NAME_LETTERS: usize = 32;

/// What a drop of the voice part does with a path.
pub type OnVoice = Box<dyn Fn(PathBuf, &mut App)>;

/// What Hushpen does with the files that are dragged, by their names.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Load<'a> {
    /// Audio, video and folders of them.
    sounds: Vec<&'a Path>,
    texts: Vec<&'a Path>,
    unknown: usize,
}

impl<'a> Load<'a> {
    pub fn of(paths: &'a [PathBuf]) -> Self {
        let mut load = Self::default();
        for path in paths {
            if is_text(path) {
                load.texts.push(path);
            } else if is_media(path) || path.is_dir() {
                load.sounds.push(path);
            } else {
                load.unknown += 1;
            }
        }
        load
    }

    pub fn only_texts(&self) -> bool {
        !self.texts.is_empty() && self.sounds.is_empty() && self.unknown == 0
    }

    /// The one sound file, which can also become a voice. A video cannot.
    pub fn one_sound(&self) -> Option<&'a Path> {
        match (self.sounds.as_slice(), self.texts.len() + self.unknown) {
            ([only], 0) if is_media(only) && !is_video(only) => Some(only),
            _ => None,
        }
    }

    /// The line of the drop area.
    pub fn line(&self) -> String {
        let hear = match self.sounds.as_slice() {
            [] => None,
            [only] => Some(format!("Turn {} into text", name_of(only))),
            many => Some(format!(
                "Turn {} files into text, one after the other",
                many.len()
            )),
        };
        let what = match self.texts.as_slice() {
            [] => None,
            [only] => Some(name_of(only)),
            many => Some(format!("{} texts", many.len())),
        };
        match (hear, what) {
            (Some(hear), Some(what)) => format!("{hear}, and open {what} in Talk back"),
            (Some(hear), None) => hear,
            (None, Some(what)) => format!("Open {what} in Talk back"),
            (None, None) => "Hushpen reads audio, video, text and Markdown files".to_owned(),
        }
    }
}

/// `.txt`, `.md`, and `.markdown`: what Talk back opens.
pub fn is_text(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        ["txt", "md", "markdown"]
            .iter()
            .any(|text| extension.eq_ignore_ascii_case(text))
    })
}

/// The name of a file, cut in the middle when it is long, so its ending stays.
fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let letters: Vec<char> = name.to_string_lossy().chars().collect();
    if letters.len() <= NAME_LETTERS {
        return letters.into_iter().collect();
    }
    let (start, end) = (NAME_LETTERS - 12, letters.len() - 11);
    let part = |letters: &[char]| letters.iter().collect::<String>();
    format!(
        "{}\u{2026}{}",
        part(&letters[..start]),
        part(&letters[end..])
    )
}

/// The drop area over the page. `voice` takes the one sound file when it is dropped on the part at
/// the right, `side` pixels wide, which then stands over the voices of Talk back.
pub fn area(
    paths: &[PathBuf],
    voice: Option<(f32, OnVoice)>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let palette = theme::palette(cx);
    let load = Load::of(paths);
    let shown = motion::enter(hook::id("drop", "area"), motion::FAST, window, cx);
    let margin = crate::window_chrome::page_margin(window);
    let (line, icon) = (load.line(), load_icon(&load));
    let voice = voice.filter(|_| load.one_sound().is_some());
    let main = target(palette, "drop.text", icon, paths.len(), line).flex_1();
    let side = voice.map(|(width, take)| {
        target(
            palette,
            "drop.voice",
            IconName::AudioLines,
            1,
            "Make a voice".to_owned(),
        )
        .flex_none()
        .w(px(width))
        .on_drop::<ExternalPaths>(move |paths, _, cx| {
            if let Some(path) = paths.paths().first() {
                take(path.clone(), cx);
            }
        })
    });
    div()
        .id(hook::id("drop", "area"))
        .test_support()
        .absolute()
        .top(px(space::TOOLBAR_HEIGHT))
        .left(px(space::SIDEBAR_WIDTH))
        .right_0()
        .bottom_0()
        .flex()
        .gap(px(size::CARD_GAP))
        .px(margin)
        .pt(px(space::SM))
        .pb(px(space::XXL))
        .bg(palette.content)
        .opacity(shown)
        .child(main)
        .children(side)
        .into_any_element()
}

fn load_icon(load: &Load) -> IconName {
    if load.only_texts() {
        IconName::Speech
    } else {
        IconName::File
    }
}

/// One place to drop on. It is a little brighter while the pointer is over it.
fn target(
    palette: Palette,
    id: &'static str,
    icon: IconName,
    count: usize,
    line: String,
) -> impl StatefulInteractiveElement + Styled + IntoElement + use<> {
    let (calm, over) = (
        theme::faded(palette.accent_mark, 0.06),
        theme::faded(palette.accent_mark, 0.14),
    );
    div()
        .id(id)
        .test_support()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::MD))
        .min_w_0()
        .h_full()
        .px(px(space::LG))
        .rounded(px(radius::GROUP))
        .border_1()
        .border_dashed()
        .border_color(palette.accent_mark)
        .bg(calm)
        // A cursor gives the place a hitbox; a drag style applies only to an element with one.
        .cursor_default()
        .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(over))
        .child(fan(palette, icon, count))
        .child(
            div()
                .id(format!("{id}.line"))
                .test_support()
                .aria_label(line.clone())
                .max_w(relative(1.0))
                .text_center()
                .text_token(HEADING)
                .text_color(palette.label)
                .child(line),
        )
}

/// Up to three icons, fanned out like cards in a hand.
fn fan(palette: Palette, icon: IconName, count: usize) -> impl IntoElement {
    let angles: &[f32] = match count {
        0 | 1 => &[0.0],
        2 => &[-0.5, 0.5],
        _ => &[-1.0, 0.0, 1.0],
    };
    div()
        .flex()
        .items_end()
        .children(angles.iter().enumerate().map(|(index, side)| {
            let turn = radians((side * size::DROP_STACK_DEGREES).to_radians());
            let icon = svg()
                .path(icon.path())
                .size(px(size::DROP_STACK_ICON))
                .text_color(palette.accent_text)
                .with_transformation(Transformation::rotate(turn));
            match index {
                0 => icon,
                _ => icon.ml(px(-size::DROP_STACK_OVERLAP)),
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(names: &[&str]) -> String {
        let paths: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
        Load::of(&paths).line()
    }

    #[test]
    fn one_line_says_what_a_drop_does() {
        assert_eq!(line(&["talk.mp3"]), "Turn talk.mp3 into text");
        assert_eq!(line(&["/a/Film.MKV"]), "Turn Film.MKV into text");
        assert_eq!(
            line(&["a.wav", "b.mp4", "c.webm"]),
            "Turn 3 files into text, one after the other"
        );
        assert_eq!(line(&["notes.md"]), "Open notes.md in Talk back");
        assert_eq!(line(&["a.txt", "b.md"]), "Open 2 texts in Talk back");
        assert_eq!(
            line(&["a.wav", "notes.md"]),
            "Turn a.wav into text, and open notes.md in Talk back"
        );
        let none = "Hushpen reads audio, video, text and Markdown files";
        assert_eq!(line(&["tax.pdf"]), none);
        assert_eq!(line(&["tax.pdf", "a.wav"]), "Turn a.wav into text");
    }

    #[test]
    fn a_long_name_keeps_its_start_and_its_ending() {
        let name = "a very long name of a recording from last week.m4a";
        let short = name_of(Path::new(name));
        assert_eq!(short, "a very long name of \u{2026}st week.m4a");
        assert_eq!(short.chars().count(), NAME_LETTERS);
    }

    #[test]
    fn only_one_sound_file_can_become_a_voice() {
        let one = |names: &[&str]| {
            let paths: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
            Load::of(&paths).one_sound().is_some()
        };
        assert!(one(&["me.wav"]));
        assert!(!one(&["me.mp4"]), "a video");
        assert!(!one(&["me.wav", "you.wav"]));
        assert!(!one(&["me.wav", "notes.md"]));
        assert!(!one(&["notes.md"]));
    }
}
