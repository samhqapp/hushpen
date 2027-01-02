use super::{PlaybackError, Player, lock};
use crate::{decode::FileDecoder, resample::TARGET_RATE};
use std::{
    path::Path,
    sync::{Arc, mpsc},
    thread,
};

const SECOND: usize = TARGET_RATE as usize;
/// How much of a long recording is read to tell how loud its speech is.
const LEVEL_SECONDS: usize = 60;

/// The gain for the recording at `path`, from its first minute. 1.0 when it cannot be read: the
/// playback itself then reports the error.
fn gain_of(path: &Path) -> f32 {
    let mut samples = Vec::new();
    if let Ok(mut decoder) = FileDecoder::open(path) {
        while samples.len() < LEVEL_SECONDS * SECOND && decoder.read(&mut samples).unwrap_or(false)
        {
        }
    }
    crate::loudness::quiet_gain(&samples, TARGET_RATE)
}

pub(super) struct Window {
    pub start: usize,
    pub length: usize,
    refill: mpsc::SyncSender<()>,
}

impl Window {
    pub fn request(&self, position: usize, buffered: usize) {
        let end = self.start + buffered;
        if position < self.length
            && (position < self.start || (end < self.length && position + SECOND >= end))
        {
            let _ = self.refill.try_send(());
        }
    }
}

impl Player {
    /// Playback only, with quiet speech at a normal loudness. Keep a second of headroom during normal play and seek by packet.
    pub fn recording(path: &Path) -> Result<Self, PlaybackError> {
        let mut decoder = FileDecoder::open(path).map_err(|err| PlaybackError(err.to_string()))?;
        let duration = decoder
            .duration_ms()
            .filter(|ms| *ms > 0)
            .ok_or_else(|| PlaybackError("Missing recording duration.".into()))?;
        let mut player = Self::from_samples(TARGET_RATE, Vec::new())?;
        player.duration_ms = duration;
        let (refill, queue) = mpsc::sync_channel(1);
        lock(&player.track).window = Some(Window {
            start: 0,
            length: (duration * u64::from(TARGET_RATE) / 1000) as usize,
            refill,
        });
        let weak = Arc::downgrade(&player.track);
        let path = path.to_owned();
        thread::Builder::new()
            .name("history-audio".into())
            .spawn(move || {
                let mut next = Vec::new();
                let mut gain = None;
                while queue.recv().is_ok() {
                    let Some(shared) = weak.upgrade() else { break };
                    let (position, end, seek) = {
                        let track = lock(&shared);
                        let window = track.window.as_ref().unwrap();
                        let at = track.position as usize;
                        let end = window.start + track.samples.len();
                        if at >= window.length
                            || (at >= window.start && (end >= window.length || at + SECOND < end))
                        {
                            continue;
                        }
                        (at, end, at < window.start || at > end)
                    };
                    let decoded = (|| {
                        let start = if seek {
                            decoder.seek_sample(position, &path)?
                        } else {
                            end
                        };
                        next.clear();
                        while next.len() < 3 * SECOND {
                            if !decoder.read(&mut next)? {
                                return Ok((start, true));
                            }
                        }
                        Ok::<_, crate::decode::DecodeError>((start, false))
                    })();
                    let gain = *gain.get_or_insert_with(|| gain_of(&path));
                    let mut track = lock(&shared);
                    track.gain = gain;
                    let (start, eof) = match decoded {
                        Ok(result) => result,
                        Err(err) => {
                            track.error = Some(err.to_string());
                            track.playing = false;
                            continue;
                        }
                    };
                    if seek {
                        Arc::make_mut(&mut track.samples).clear();
                        track.window.as_mut().unwrap().start = start;
                    } else {
                        let discard = position - track.window.as_ref().unwrap().start;
                        Arc::make_mut(&mut track.samples).drain(..discard);
                        track.window.as_mut().unwrap().start = position;
                    }
                    Arc::make_mut(&mut track.samples).extend_from_slice(&next);
                    let window = track.window.as_mut().unwrap();
                    if eof {
                        window.length = start + next.len();
                    }
                    // A second seek may have arrived while this block was decoding.
                    let window = track.window.as_ref().unwrap();
                    window.request(track.position as usize, track.samples.len());
                }
            })
            .map_err(|err| PlaybackError(err.to_string()))?;
        Ok(player)
    }
}
