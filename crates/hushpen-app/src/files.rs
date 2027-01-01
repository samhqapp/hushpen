//! Files on their way in. Audio and video become text in the Transcribe queue, and text files open
//! in Talk back, wherever in the window they are dropped.

pub mod drop;
pub mod extras;
pub mod panel;

use crate::import::Import;
use crate::read_aloud::ReadAloud;
use crate::views::View;
use drop::Load;
use gpui_kit::{Context, Entity};
use hushpen_speech::TextFormat;
use std::path::PathBuf;

pub struct Files {
    import: Entity<Import>,
    read_aloud: Option<Entity<ReadAloud>>,
}

impl Files {
    /// `read_aloud` is `None` where the window could not give it a text area.
    pub fn new(
        import: Entity<Import>,
        read_aloud: Option<Entity<ReadAloud>>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&import, |_, _, cx| cx.notify()).detach();
        if let Some(read) = &read_aloud {
            cx.observe(read, |_, _, cx| cx.notify()).detach();
        }
        Self { import, read_aloud }
    }

    pub fn import(&self) -> &Entity<Import> {
        &self.import
    }

    pub fn read_aloud(&self) -> Option<&Entity<ReadAloud>> {
        self.read_aloud.as_ref()
    }

    /// The view that shows what becomes of `paths`.
    pub fn view_of(&self, paths: &[PathBuf]) -> View {
        let load = Load::of(paths);
        if self.read_aloud.is_some() && load.only_texts() {
            View::TalkBack
        } else {
            View::Manual
        }
    }

    /// Files dropped on the window. Text files open in Talk back; the rest goes in the queue, which
    /// says what it cannot read.
    pub fn drop_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(read) = self.read_aloud.clone() else {
            self.add(paths, cx);
            return;
        };
        let (texts, rest): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(|path| drop::is_text(path));
        if !texts.is_empty() {
            read.update(cx, |read, cx| read.open_text_files(&texts, cx));
        }
        self.add(rest, cx);
    }

    fn add(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if !paths.is_empty() {
            self.import
                .update(cx, |import, cx| import.add_paths(paths, cx));
        }
    }

    /// Puts a text in Talk back and plays it, for Read aloud again in History. A refusal shows
    /// there.
    pub fn read_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.put_text(text, true, cx);
    }

    /// Puts pasted text in Talk back, ready to play.
    pub fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.put_text(text, false, cx);
    }

    fn put_text(&mut self, text: &str, play: bool, cx: &mut Context<Self>) {
        let Some(read) = self.read_aloud.clone() else {
            return;
        };
        read.update(cx, |read, cx| {
            read.set_text(text, TextFormat::Plain, cx);
            if play {
                let _ = read.play(cx);
            }
        });
    }
}

#[cfg(test)]
mod tests;
