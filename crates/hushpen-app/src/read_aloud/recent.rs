//! The texts that were read last, for "Go on where you stopped" on an empty Talk back. They are the
//! reads of History, and each row there keeps how far its read was heard.

use super::deck::{Audio, Deck, Pieces};
use super::{Begin, ReadAloud, ReadEvent};
use crate::history::export::default_directory;
use crate::history::save_dialog;
use crate::hook;
use crate::tts_host::VoiceModel;
use gpui_kit::Context;
use hushpen_audio::{PlaybackError, Player};
use hushpen_speech::TextFormat;
use hushpen_store::history::{self, ReadPlace, Row};
use serde_json::{Value, json};
use std::path::PathBuf;

/// The most texts the page lists.
pub(super) const MOST: usize = 3;
/// How many reads it looks at, since a text that was read more than once shows once.
const LOOKED_AT: usize = 12;
/// How far a read goes on before its place is kept again. A pause keeps it at once.
const KEEP_EVERY_MS: u64 = 10_000;
/// A read that stopped this close to its end, or in its last twentieth, was heard to the end.
const END_MS: u64 = 1_500;
/// The most words of a text that stand for its title.
const TITLE_WORDS: usize = 24;

/// A text that was read, as the page lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Recent {
    /// The id of its History row.
    pub id: String,
    /// The name of its file, or its first words.
    pub title: String,
    /// `4 min left, Heart`.
    pub detail: String,
    /// The part that was heard, from 0 to 1.
    pub heard: f32,
    /// Its sound is kept, so it can be saved.
    pub has_audio: bool,
}

/// The sound of an earlier read, from the disk.
pub(super) struct Opened {
    row: Row,
    text: String,
    place: ReadPlace,
    result: Result<(u32, Vec<f32>), PlaybackError>,
}

fn ended(place: &ReadPlace) -> bool {
    place.at_ms > 0 && place.at_ms + END_MS.min(place.total_ms / 20) >= place.total_ms
}

/// `40 s`, or `4 min` from a minute on.
fn about(ms: u64) -> String {
    let seconds = ms.div_ceil(1_000);
    if seconds < 60 {
        format!("{seconds} s")
    } else {
        format!("{} min", (seconds + 30) / 60)
    }
}

/// Where the read of `row` stopped. A row of an older version, or of another device, was never
/// heard here.
fn place_of(row: &Row) -> ReadPlace {
    let kept = row.facts.as_ref().and_then(|facts| facts.read.clone());
    let mut place = kept.unwrap_or_default();
    if place.total_ms == 0 {
        place.total_ms = u64::try_from(row.duration_ms).unwrap_or(0);
    }
    place
}

impl Recent {
    fn of(row: &Row) -> Option<Self> {
        let text = row.final_text.as_deref()?;
        let place = place_of(row);
        let words: Vec<&str> = text.split_whitespace().take(TITLE_WORDS).collect();
        let (left, heard) = if ended(&place) {
            ("Played to the end".to_owned(), 1.0)
        } else if place.at_ms == 0 {
            (about(place.total_ms), 0.0)
        } else {
            let left = place.total_ms - place.at_ms;
            (
                format!("{} left", about(left)),
                place.at_ms as f32 / place.total_ms as f32,
            )
        };
        let voice = row.source_name.as_deref().filter(|name| !name.is_empty());
        Some(Self {
            id: row.id.clone(),
            title: place.name.unwrap_or_else(|| words.join(" ")),
            detail: voice.map_or_else(|| left.clone(), |voice| format!("{left}, {voice}")),
            heard,
            has_audio: row.audio_path.is_some(),
        })
    }

    pub(super) fn json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "detail": self.detail,
            "heard": self.heard,
            "has_audio": self.has_audio,
        })
    }
}

impl ReadAloud {
    /// The texts that were read last, newest first.
    pub fn recents(&self) -> &[Recent] {
        &self.recents
    }

    /// Reads the list again, such as when the page opens: History may have lost a row.
    pub fn load_recents(&mut self) {
        let rows = history::reads(&self.storage.database, LOOKED_AT).unwrap_or_else(|error| {
            log::warn!("the last reads could not be listed: {error}");
            Vec::new()
        });
        let mut texts: Vec<&Option<String>> = Vec::new();
        let mut recents = Vec::new();
        for row in &rows {
            if texts.contains(&&row.final_text) {
                continue;
            }
            texts.push(&row.final_text);
            recents.extend(Recent::of(row));
        }
        recents.truncate(MOST);
        self.recents = recents;
    }

    /// How far the read of the page is, as its History row keeps it.
    pub(super) fn place(&self) -> Option<ReadPlace> {
        let time = self.read.timeline();
        let audio = self.read.audio.as_ref()?;
        let request = &audio.request;
        Some(ReadPlace {
            at_ms: time.position,
            total_ms: time.total,
            name: audio.name.clone(),
            voice: request.voice.clone().filter(|_| !audio.mixed),
            speed: (request.speed * 100.0).round() as u16,
            parts: if audio.complete {
                audio.pieces.kept()
            } else {
                Vec::new()
            },
        })
    }

    /// Keeps the place of a read that is in History: now and then while it plays, and at once when
    /// it stands.
    pub(super) fn keep_place(&mut self) {
        let Some(place) = self.place() else {
            return;
        };
        let playing = self.read.playing();
        let Some(audio) = &mut self.read.audio else {
            return;
        };
        let Some(id) = &audio.row else {
            return;
        };
        let near = |kept: u64| {
            kept == place.at_ms || playing && kept.abs_diff(place.at_ms) < KEEP_EVERY_MS
        };
        if audio.kept_at.is_some_and(near) {
            return;
        }
        if let Err(error) = history::keep_read_place(&self.storage.database, id, &place) {
            log::warn!("the place of a read was not kept: {error}");
        }
        audio.kept_at = Some(place.at_ms);
        if !playing {
            self.load_recents();
        }
    }

    /// Goes on with an earlier text where it stopped, or from its start after its end.
    pub fn go_on_with(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let row = history::get(&self.storage.database, id).ok().flatten();
        let text = row.as_ref().and_then(|row| row.final_text.clone());
        let (Some(row), Some(text)) = (row, text) else {
            self.load_recents();
            return self.refuse("That text is no longer in History.".into(), cx);
        };
        self.error = None;
        let place = place_of(&row);
        self.set_text(&text, TextFormat::Plain, cx);
        self.name.clone_from(&place.name);
        hook::record_event("read", "go on with");
        let Some(file) = self.sound_of(&row) else {
            return self.speak_from(row.id, &place, cx);
        };
        self.opening = Some(row.id.clone());
        let events = self.events.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let result = hushpen_audio::read_samples(&file);
            let _ = events.unbounded_send(ReadEvent::Opened(Box::new(Opened {
                row,
                text,
                place,
                result,
            })));
        }));
        if let Err(error) = spawned {
            self.opening = None;
            return self.refuse(format!("The sound could not start: {error}"), cx);
        }
        cx.notify();
        Ok(())
    }

    /// The file with the sound of `row`, while it is there.
    fn sound_of(&self, row: &Row) -> Option<PathBuf> {
        let path = self.storage.data.root().join(row.audio_path.as_deref()?);
        path.is_file().then_some(path)
    }

    /// Plays the sound of an earlier read from its place. The voice and the speed that are set now
    /// take over when they differ, as they do in a read that plays.
    pub(super) fn opened(&mut self, opened: Opened, cx: &mut Context<Self>) {
        let Opened {
            row,
            text,
            place,
            result,
        } = opened;
        // Something else plays by now.
        if self.opening.as_deref() != Some(row.id.as_str()) {
            return;
        }
        self.opening = None;
        let player = match result.and_then(|(rate, samples)| Player::from_samples(rate, samples)) {
            Ok(player) if self.silent => player.silenced(),
            Ok(player) => player,
            Err(error) => {
                log::warn!("the sound of an earlier read is spoken anew: {error}");
                // A failure to start shows in the error line.
                let _ = self.speak_from(row.id, &place, cx);
                return;
            }
        };
        let model = VoiceModel::ALL
            .into_iter()
            .find(|model| Some(model.key()) == row.model_id.as_deref())
            .unwrap_or_else(|| self.model());
        let total = player.duration_ms();
        let pieces = Pieces::of_kept(&text, &place.parts, total);
        let at = if ended(&place) { 0 } else { place.at_ms };
        self.keep_place();
        self.read.halt();
        self.read = Deck {
            job: None,
            audio: Some(Audio {
                request: super::Request {
                    model,
                    text,
                    voice: place.voice,
                    speed: f32::from(place.speed.max(1)) / 100.0,
                },
                player,
                pieces,
                complete: true,
                voice_name: row.source_name.unwrap_or_default(),
                language: row.language_requested,
                mixed: false,
                in_history: true,
                row: Some(row.id),
                kept_at: None,
                name: place.name,
            }),
        };
        self.read.seek(at);
        // A failure to start shows in the error line.
        let _ = self.toggle(cx);
    }

    /// Speaks an earlier text anew, since its sound is gone, and plays from its place.
    fn speak_from(
        &mut self,
        id: String,
        place: &ReadPlace,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let request = match self.request(cx) {
            Ok(request) => request,
            Err(message) => return self.refuse(message, cx),
        };
        let mut begin = Begin::playing();
        if place.at_ms > 0 && !ended(place) {
            let pieces = Pieces::of_kept(&request.text, &place.parts, place.total_ms);
            let byte = pieces.sentence_start(place.at_ms, request.speed);
            begin.jump = (byte > 0).then_some(byte);
        }
        self.start(request, true, begin, cx)?;
        // Its row stays the one in History.
        if let Some(audio) = &mut self.read.audio {
            audio.in_history = true;
            audio.row = Some(id);
        }
        Ok(())
    }

    /// Asks where to save the sound of an earlier read, and writes it there.
    pub fn save_recent(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.choosing {
            return Ok(());
        }
        let row = history::get(&self.storage.database, id).ok().flatten();
        let Some(file) = row.and_then(|row| self.sound_of(&row)) else {
            self.load_recents();
            return self.refuse("The sound of that text is no longer kept.".into(), cx);
        };
        (self.error, self.info) = (None, None);
        self.choosing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let name = "Read aloud.wav".into();
            let chosen = save_dialog::choose(cx, "Export audio", default_directory(), name).await;
            let _ = this.update(cx, |me, cx| {
                me.choosing = false;
                match chosen {
                    Ok(Some(path)) => me.copy_sound(file, path.with_extension("wav")),
                    Ok(None) => {}
                    Err(message) => me.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    fn copy_sound(&mut self, file: PathBuf, path: PathBuf) {
        let events = self.events.clone();
        let target = path.clone();
        let spawned = (self.spawn)(Box::new(move || {
            let result = hushpen_audio::read_samples(&file)
                .and_then(|(rate, samples)| hushpen_audio::write_wav(&target, rate, &samples))
                .map_err(|error| error.to_string());
            let _ = events.unbounded_send(ReadEvent::Exported {
                path: target,
                result,
            });
        }));
        if let Err(error) = spawned {
            self.exported(&path, Err(error.to_string()));
        }
    }
}
