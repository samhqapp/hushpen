//! Playback of a saved WAV on the default output device, with pause, seek, and a position.
//!
//! Long History recordings decode ahead on a worker. The output callback only reads memory.
//! The output stream opens on a thread of its own at the first
//! `play`, because opening one takes up to a second on PulseAudio and the window must not wait
//! for it. The stream closes when the player is dropped.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize};
use std::fmt;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

mod recording;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackError(pub String);

impl fmt::Display for PlaybackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlaybackError {}

/// The decoded audio and where the output is in it. The output callback and the window share
/// one of these.
struct Track {
    /// Mono samples at `rate`.
    samples: Arc<Vec<f32>>,
    window: Option<recording::Window>,
    rate: u32,
    /// The next sample to play, in `samples`, with a fraction.
    position: f64,
    playing: bool,
    /// Output frames left of the fade-out that `pause` started; zero when none runs.
    fading: u32,
    /// Raises a quiet recording to a normal loudness; 1.0 plays the samples as they are.
    gain: f32,
    /// The sample rate of the output device. Zero until the output has opened.
    out_rate: u32,
    /// The filter from `rate` to `out_rate`, ready before the output stream starts.
    filter: Option<Interpolator>,
    error: Option<String>,
}

/// How long `pause` fades the sound out: a cut in the middle of a wave clicks.
const FADE_MS: u32 = 8;

/// Input samples on each side of the point the interpolator plays: 32 is 1.3 ms at 24 kHz.
const TAPS: usize = 32;
/// Rows of the filter table between two input samples. A point between two rows mixes them.
const PHASES: usize = 128;

/// A windowed-sinc low-pass sampled at `PHASES + 1` points between two input samples, for a
/// rate change that adds no sound of its own. Linear interpolation mirrors the top of the band
/// above it: from 24 kHz Kokoro speech to a 48 kHz device, the 6-12 kHz of every "s" and "t"
/// came back at 12-18 kHz only 5 dB quieter, a sharp crackle on top of the voice.
struct Interpolator {
    /// Row `p` holds the `2 * TAPS` weights of the inputs `index + 1 - TAPS ..= index + TAPS`
    /// for the point `index + p / PHASES`.
    table: Vec<f32>,
}

impl Interpolator {
    fn new(rate: u32, out_rate: u32) -> Self {
        use std::f64::consts::PI;
        // The cutoff in cycles per input sample: under the lower of the two Nyquist rates, with
        // room for the filter to fall before it.
        let cutoff = 0.45 * (f64::from(out_rate) / f64::from(rate)).min(1.0);
        let mut table = Vec::with_capacity((PHASES + 1) * 2 * TAPS);
        for phase in 0..=PHASES {
            let fraction = phase as f64 / PHASES as f64;
            let row: [f64; 2 * TAPS] = std::array::from_fn(|tap| {
                // The distance from the point to this input, in input samples.
                let t = tap as f64 + 1.0 - TAPS as f64 - fraction;
                let x = 2.0 * cutoff * t;
                let sinc = if x == 0.0 {
                    1.0
                } else {
                    (PI * x).sin() / (PI * x)
                };
                let w = t / TAPS as f64;
                sinc * (0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos())
            });
            // Each row sums to 1, so a steady level plays at the same level.
            let sum: f64 = row.iter().sum();
            table.extend(row.iter().map(|weight| (weight / sum) as f32));
        }
        Self { table }
    }

    /// The sound at `position`. An input outside `samples` counts as the nearest one inside
    /// it: the next piece of streamed speech or the next decoded block is not there yet.
    fn at(&self, samples: &[f32], position: f64) -> f32 {
        let index = position as usize;
        let phase = position.fract() * PHASES as f64;
        let row = (phase as usize).min(PHASES - 1);
        let mix = (phase - row as f64) as f32;
        let (low, high) = (
            &self.table[row * 2 * TAPS..(row + 1) * 2 * TAPS],
            &self.table[(row + 1) * 2 * TAPS..(row + 2) * 2 * TAPS],
        );
        let last = samples.len() - 1;
        let first = index as isize + 1 - TAPS as isize;
        let mut value = 0.0;
        for tap in 0..2 * TAPS {
            let input = samples[(first + tap as isize).clamp(0, last as isize) as usize];
            value += input * (low[tap] + (high[tap] - low[tap]) * mix);
        }
        value
    }
}

impl Track {
    /// Writes the next frames of the track, or silence while it is paused or ended. A
    /// band-limited filter turns the file rate into the device rate (see [`Interpolator`]).
    fn fill<T: FromSample<f32> + Copy>(&mut self, out: &mut [T], channels: usize) {
        let step = f64::from(self.rate) / f64::from(self.out_rate.max(1));
        let length = self
            .window
            .as_ref()
            .map_or(self.samples.len(), |w| w.length);
        let start = self.window.as_ref().map_or(0, |w| w.start);
        for frame in out.chunks_mut(channels.max(1)) {
            let mut value = 0.0;
            if self.playing {
                let index = self.position as usize;
                if index >= length {
                    self.playing = false;
                    self.fading = 0;
                    self.position = length as f64;
                } else if index >= start && index - start < self.samples.len() {
                    let at = self.position - start as f64;
                    value = match &self.filter {
                        Some(filter) if self.rate != self.out_rate => filter.at(&self.samples, at),
                        _ => self.samples[at as usize],
                    };
                    if self.gain != 1.0 {
                        value = crate::loudness::soft_knee(value * self.gain);
                    }
                    self.position += step;
                }
                if self.fading > 0 {
                    value *= self.fading as f32 / self.fade_frames() as f32;
                    self.fading -= 1;
                    self.playing = self.fading > 0;
                }
            }
            frame.fill(T::from_sample_(value));
        }
        if self.playing
            && let Some(window) = &self.window
        {
            window.request(self.position as usize, self.samples.len());
        }
    }

    fn position_ms(&self) -> u64 {
        (self.position / f64::from(self.rate) * 1000.0) as u64
    }

    fn fade_frames(&self) -> u32 {
        (self.out_rate * FADE_MS / 1000).max(1)
    }

    /// Stops the sound: over [`FADE_MS`] while the output plays it, at once otherwise.
    fn pause(&mut self) {
        if self.playing && self.out_rate > 0 && self.fading == 0 {
            self.fading = self.fade_frames();
        } else if self.fading == 0 {
            self.playing = false;
        }
    }
}

fn lock(track: &Mutex<Track>) -> MutexGuard<'_, Track> {
    track
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct Player {
    track: Arc<Mutex<Track>>,
    duration_ms: u64,
    requests: Option<Sender<()>>,
    started: bool,
    /// Never opens an output device: `play` only marks the track as playing.
    silent: bool,
}

impl Player {
    /// Decodes the file. Opens no device.
    pub fn open(path: &Path) -> Result<Self, PlaybackError> {
        let (samples, rate) = decode(path)?;
        Self::from_samples(rate, samples)
    }

    /// Plays mono samples that are already in memory, such as synthesized speech. Opens no
    /// device.
    pub fn from_samples(rate: u32, samples: Vec<f32>) -> Result<Self, PlaybackError> {
        if rate == 0 {
            return Err(PlaybackError("the audio has no sample rate".into()));
        }
        let duration_ms = (samples.len() as u64 * 1000) / u64::from(rate);
        let track = Arc::new(Mutex::new(Track {
            samples: Arc::new(samples),
            window: None,
            rate,
            position: 0.0,
            playing: false,
            fading: 0,
            gain: 1.0,
            out_rate: 0,
            filter: None,
            error: None,
        }));
        Ok(Self {
            track,
            duration_ms,
            requests: None,
            started: false,
            silent: false,
        })
    }

    /// Plays quiet speech at a normal loudness. The samples and the file stay as they are.
    pub fn at_normal_loudness(self) -> Self {
        {
            let mut track = lock(&self.track);
            track.gain = crate::loudness::quiet_gain(&track.samples, track.rate);
        }
        self
    }

    /// A player for tests of the code around it: it opens no device and its position stays
    /// where `seek_ms` puts it.
    pub fn silent(path: &Path) -> Result<Self, PlaybackError> {
        Self::open(path).map(Self::silenced)
    }

    /// The same player with no output device, for tests of the code around it.
    pub fn silenced(mut self) -> Self {
        self.silent = true;
        self
    }

    /// Writes the audio so far as a WAV (see [`write_wav`]).
    pub fn write_wav(&self, path: &Path) -> Result<(), PlaybackError> {
        let track = lock(&self.track);
        write_wav(path, track.rate, &track.samples)
    }

    /// Share the finished audio with history and export writers without blocking playback.
    pub fn samples(&self) -> (u32, Arc<Vec<f32>>) {
        let track = lock(&self.track);
        (track.rate, track.samples.clone())
    }

    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    pub fn position_ms(&self) -> u64 {
        lock(&self.track).position_ms().min(self.duration_ms)
    }

    /// False from `pause` on, while its fade-out still sounds.
    pub fn is_playing(&self) -> bool {
        let track = lock(&self.track);
        track.playing && track.fading == 0
    }

    /// Why the output could not open or stopped, once it has.
    pub fn error(&self) -> Option<String> {
        lock(&self.track).error.clone()
    }

    /// Starts or resumes. From the end it starts again from the beginning.
    pub fn play(&mut self) {
        {
            let mut track = lock(&self.track);
            if track.position as usize
                >= track
                    .window
                    .as_ref()
                    .map_or(track.samples.len(), |w| w.length)
            {
                track.position = 0.0;
            }
            if let Some(window) = &track.window {
                window.request(track.position as usize, track.samples.len());
            }
            track.error = None;
            track.playing = true;
            track.fading = 0;
        }
        if !self.started && !self.silent {
            self.started = true;
            let (requests, queue) = mpsc::channel();
            let shared = Arc::clone(&self.track);
            let spawned = thread::Builder::new()
                .name("hushpen-playback".into())
                .spawn(move || run(&queue, &shared));
            match spawned {
                Ok(_) => self.requests = Some(requests),
                Err(error) => self.fail(format!("the playback thread did not start: {error}")),
            }
        }
    }

    /// Adds samples at the end, such as the next chunk of speech while the first plays. A
    /// player that ran out of audio stays stopped; `play` then goes on from where it stopped.
    pub fn append(&mut self, samples: &[f32]) {
        let mut track = lock(&self.track);
        Arc::make_mut(&mut track.samples).extend_from_slice(samples);
        self.duration_ms = (track.samples.len() as u64 * 1000) / u64::from(track.rate);
    }

    /// Stops the sound with a short fade-out, so it ends without a click.
    pub fn pause(&mut self) {
        lock(&self.track).pause();
    }

    /// Moves to `ms`, keeping playing or paused as it is.
    pub fn seek_ms(&mut self, ms: u64) {
        let mut track = lock(&self.track);
        let ms = ms.min(self.duration_ms);
        track.position = ms as f64 * f64::from(track.rate) / 1000.0;
        if let Some(window) = &track.window {
            window.request(track.position as usize, track.samples.len());
        }
    }

    fn fail(&self, message: String) {
        let mut track = lock(&self.track);
        track.playing = false;
        track.error = Some(message);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // The thread ends when its queue closes, which drops the stream after the fade-out.
        self.pause();
        self.requests = None;
    }
}

fn decode(path: &Path) -> Result<(Vec<f32>, u32), PlaybackError> {
    let fail =
        |error: &dyn fmt::Display| PlaybackError(format!("could not read the audio: {error}"));
    if path.extension().is_some_and(|ext| ext == "m4a") {
        let mut reader = crate::decode::FileDecoder::open(path).map_err(|e| fail(&e))?;
        let mut mono = Vec::new();
        while reader.read(&mut mono).map_err(|e| fail(&e))? {}
        return Ok((mono, crate::session::spec().sample_rate));
    }
    let mut reader = hound::WavReader::open(path).map_err(|error| fail(&error))?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels.max(1));
    if spec.sample_rate == 0 {
        return Err(PlaybackError("the audio has no sample rate".into()));
    }
    let interleaved: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Float, 32) => reader
            .samples::<f32>()
            .collect::<Result<_, _>>()
            .map_err(|error| fail(&error))?,
        (hound::SampleFormat::Int, bits @ 8..=32) => {
            let scale = (1_i64 << (bits - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|sample| sample.map(|value| value as f32 / scale))
                .collect::<Result<_, _>>()
                .map_err(|error| fail(&error))?
        }
        _ => return Err(PlaybackError("the audio format is not supported".into())),
    };
    if channels == 1 {
        return Ok((interleaved, spec.sample_rate));
    }
    let mono = interleaved
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();
    Ok((mono, spec.sample_rate))
}

/// The sound of a recording or of its compact archive as mono samples, with their rate.
pub fn read_samples(path: &Path) -> Result<(u32, Vec<f32>), PlaybackError> {
    decode(path).map(|(samples, rate)| (rate, samples))
}

/// Writes mono samples as a 16-bit PCM WAV, such as an export of synthesized speech. The file
/// appears at `path` only once it is complete.
pub fn write_wav(path: &Path, rate: u32, samples: &[f32]) -> Result<(), PlaybackError> {
    let fail =
        |error: &dyn fmt::Display| PlaybackError(format!("could not write the audio: {error}"));
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = Path::new(&part);
    let write = || -> Result<(), PlaybackError> {
        let mut writer = hound::WavWriter::create(part, spec).map_err(|error| fail(&error))?;
        for sample in samples {
            writer
                .write_sample(i16::from_sample_(*sample))
                .map_err(|error| fail(&error))?;
        }
        writer.finalize().map_err(|error| fail(&error))?;
        std::fs::rename(part, path).map_err(|error| fail(&error))
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(part);
    })
}

/// The output thread: opens the device and holds the stream until the player is dropped.
fn run(queue: &Receiver<()>, track: &Arc<Mutex<Track>>) {
    let host = crate::host::OutputHost::take();
    let stream = match open_output(&host, track) {
        Ok(stream) => stream,
        Err(message) => {
            log::warn!("could not open the output device for playback: {message}");
            let mut track = lock(track);
            track.playing = false;
            track.error = Some("The sound output could not be opened.".into());
            return;
        }
    };
    while queue.recv().is_ok() {}
    // A dropped player fades out first; a few device buffers cover the fade.
    if lock(track).fading > 0 {
        thread::sleep(std::time::Duration::from_millis(u64::from(FADE_MS) * 6));
    }
    drop(stream);
}

fn open_output(host: &cpal::Host, track: &Arc<Mutex<Track>>) -> Result<cpal::Stream, String> {
    let device = host
        .default_output_device()
        .ok_or("there is no output device")?;
    let (device, config) =
        crate::host::with_config(host, device, |device| device.default_output_config())
            .map_err(|error| error.to_string())?;
    let mut stream_config = config.config();
    let (rate, channels) = (
        stream_config.sample_rate,
        usize::from(stream_config.channels),
    );
    prepare_output(track, rate);
    let build = |stream_config: StreamConfig| match config.sample_format() {
        SampleFormat::F32 => typed::<f32>(&device, stream_config, channels, track),
        SampleFormat::I16 => typed::<i16>(&device, stream_config, channels, track),
        SampleFormat::U16 => typed::<u16>(&device, stream_config, channels, track),
        SampleFormat::I32 => typed::<i32>(&device, stream_config, channels, track),
        other => {
            log::warn!("unsupported output sample format {other:?}");
            Err(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig))
        }
    };
    // PulseAudio queues about 2 s of output unless a buffer size is requested. The position
    // would run that far ahead of the sound, and a seek would play 2 s of the old place first.
    let mut built = None;
    if let SupportedBufferSize::Range { min, max } = *config.buffer_size() {
        stream_config.buffer_size = BufferSize::Fixed((rate / 10).clamp(min, max));
        built = build(stream_config).ok();
        stream_config.buffer_size = BufferSize::Default;
    }
    let stream = match built {
        Some(stream) => stream,
        None => build(stream_config).map_err(|error| error.to_string())?,
    };
    stream.play().map_err(|error| error.to_string())?;
    Ok(stream)
}

fn prepare_output(track: &Mutex<Track>, rate: u32) {
    // Building the sinc table is much more expensive than swapping it in.
    let input = lock(track).rate;
    let filter = (input != rate).then(|| Interpolator::new(input, rate));
    let mut track = lock(track);
    track.out_rate = rate;
    track.filter = filter;
}

fn typed<T>(
    device: &cpal::Device,
    config: StreamConfig,
    channels: usize,
    track: &Arc<Mutex<Track>>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    let data_track = Arc::clone(track);
    let error_track = Arc::clone(track);
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            lock(&data_track).fill(data, channels);
        },
        move |error| {
            log::debug!("playback output stream: {error}");
            if crate::host::stream_goes_on(&error) {
                return;
            }
            let mut track = lock(&error_track);
            track.playing = false;
            track.error = Some("The sound output stopped.".into());
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writers_share_finished_audio_and_keep_their_snapshot_on_append() {
        let mut player = Player::from_samples(24_000, vec![0.1]).unwrap();
        let (_, saved) = player.samples();
        assert!(Arc::ptr_eq(&saved, &player.samples().1));
        player.append(&[0.2]);
        assert_eq!(saved.as_slice(), &[0.1]);
        assert_eq!(player.samples().1.as_slice(), &[0.1, 0.2]);
    }

    fn track(samples: Vec<f32>, rate: u32, out_rate: u32) -> Track {
        Track {
            samples: Arc::new(samples),
            window: None,
            rate,
            position: 0.0,
            playing: true,
            fading: 0,
            gain: 1.0,
            out_rate,
            filter: (rate != out_rate).then(|| Interpolator::new(rate, out_rate)),
            error: None,
        }
    }

    #[test]
    fn integer_output_uses_the_prepared_filter_and_converts_each_frame_once() {
        let shared = Mutex::new(track(vec![0.25; 240], 24_000, 24_000));
        prepare_output(&shared, 48_000);
        let mut track = lock(&shared);
        let table = track.filter.as_ref().unwrap().table.as_ptr();
        let mut out = [0_i16; 960];
        track.fill(&mut out, 2);
        assert_eq!(track.filter.as_ref().unwrap().table.as_ptr(), table);
        assert!(
            out.as_chunks::<2>()
                .0
                .iter()
                .all(|f| f[0] == f[1] && (8191..=8193).contains(&f[0]))
        );
        assert_eq!(track.position, 240.0);
    }

    fn write_ramp(path: &Path, rate: u32, channels: u16, frames: usize) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for index in 0..frames {
            for _ in 0..channels {
                writer.write_sample((index % 100) as i16 * 100).unwrap();
            }
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn history_seeks_both_directions_and_refills_without_retaining_the_whole_clip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.wav");
        write_ramp(&path, 16_000, 1, 16_000 * 65);
        let mut player = Player::recording(&path).unwrap().silenced();
        player.play();
        for ms in [0, 2432, 62123, 443, 64999] {
            player.seek_ms(ms);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            loop {
                let mut track = lock(&player.track);
                assert_eq!(track.error, None);
                let at = track.position as usize;
                assert_eq!(at as u64, ms * 16);
                let start = track.window.as_ref().unwrap().start;
                if (start..start + track.samples.len()).contains(&at) {
                    assert!(track.samples.len() < 6 * 16_000);
                    track.out_rate = track.rate;
                    let mut sample = [0.0_f32];
                    track.fill(&mut sample, 1);
                    assert!(
                        (sample[0] - (at % 100) as f32 * 100.0 / 32768.0).abs() < 0.001,
                        "at {ms} ms, sample {at}, start {start}, got {}",
                        sample[0]
                    );
                    break;
                }
                drop(track);
                assert!(
                    std::time::Instant::now() < deadline,
                    "seek timed out at {ms}"
                );
                thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn archived_aac_seeks_and_supplies_real_samples() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.wav");
        let archive = dir.path().join("sample.m4a");
        write_ramp(&path, 16_000, 1, 16_000 * 12);
        assert!(
            std::process::Command::new("/usr/bin/afconvert")
                .args(["-f", "m4af", "-d", "aac", "-b", "48000"])
                .arg(&path)
                .arg(&archive)
                .status()
                .unwrap()
                .success()
        );
        let mut player = Player::recording(&archive).unwrap().silenced();
        player.play();
        for ms in [9600, 1200, 5100] {
            player.seek_ms(ms);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            loop {
                let mut track = lock(&player.track);
                assert_eq!(track.error, None);
                let mut samples = [0.0_f32; 1024];
                track.out_rate = track.rate;
                track.fill(&mut samples, 1);
                if samples.iter().any(|v| v.abs() > 0.01) {
                    break;
                }
                drop(track);
                assert!(
                    std::time::Instant::now() < deadline,
                    "missing audio at {ms} ms"
                );
                thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    #[test]
    fn the_position_advances_with_the_frames_that_are_played() {
        let mut track = track(vec![0.5; 16_000], 16_000, 16_000);
        let mut out = vec![0.0_f32; 8_000];
        track.fill(&mut out, 1);
        assert_eq!(track.position_ms(), 500);
        assert!(out.iter().all(|sample| (*sample - 0.5).abs() < 1e-6));
    }

    #[test]
    fn a_higher_output_rate_plays_the_same_time_and_fills_every_channel() {
        let mut track = track(vec![0.25; 16_000], 16_000, 48_000);
        let mut out = vec![0.0_f32; 48_000 * 2];
        track.fill(&mut out, 2);
        assert_eq!(track.position_ms(), 1_000);
        assert!(out.chunks(2).all(|frame| frame[0] == frame[1]));
    }

    fn tone(hz: f64, rate: u32, at: usize) -> f32 {
        (0.5 * (std::f64::consts::TAU * hz * at as f64 / f64::from(rate)).sin()) as f32
    }

    /// The power of `out` at `hz`, from one bin of a Fourier transform.
    fn power(out: &[f32], rate: u32, hz: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (at, sample) in out.iter().enumerate() {
            let angle = std::f64::consts::TAU * hz * at as f64 / f64::from(rate);
            re += f64::from(*sample) * angle.cos();
            im += f64::from(*sample) * angle.sin();
        }
        re * re + im * im
    }

    #[test]
    fn a_rate_change_adds_no_mirror_sound_above_the_voice() {
        // 10 kHz is the top of an "s" in 24 kHz Kokoro speech. Linear interpolation to a 48 kHz
        // device also played it at 14 kHz, only 6 dB quieter: the sharp crackle on the voice.
        let samples = (0..24_000).map(|at| tone(10_000.0, 24_000, at)).collect();
        let mut track = track(samples, 24_000, 48_000);
        let mut out = vec![0.0_f32; 46_000];
        track.fill(&mut out, 1);
        let out = &out[1_000..45_000];
        let (voice, mirror) = (power(out, 48_000, 10_000.0), power(out, 48_000, 14_000.0));
        let db = 10.0 * (mirror / voice).log10();
        assert!(
            db < -60.0,
            "the mirror at 14 kHz is {db:.1} dB under the tone"
        );
    }

    #[test]
    fn speech_appended_while_it_plays_joins_without_a_jump() {
        // 0.1 s pieces of a 200 Hz tone at 24 kHz, each appended when under 50 ms is left, as
        // Read aloud appends the next sentence.
        let piece = |from: usize| -> Vec<f32> {
            (from..from + 2_400)
                .map(|at| tone(200.0, 24_000, at))
                .collect()
        };
        let mut player = Player::from_samples(24_000, piece(0)).unwrap();
        player.silent = true;
        prepare_output(&player.track, 48_000);
        lock(&player.track).playing = true;
        let (mut out, mut appended) = (Vec::new(), 2_400);
        while out.len() < 44_000 {
            let mut block = [0.0_f32; 480];
            lock(&player.track).fill(&mut block, 1);
            out.extend(block);
            if appended as f64 - lock(&player.track).position < 1_200.0 {
                player.append(&piece(appended));
                appended += 2_400;
            }
        }
        for (at, sample) in out.iter().enumerate().skip(TAPS * 2) {
            let expected = tone(200.0, 48_000, at);
            assert!(
                (sample - expected).abs() < 1e-3,
                "{sample} at {at}, expected {expected}"
            );
        }
    }

    #[test]
    fn a_paused_track_is_silent_and_keeps_its_position() {
        let mut track = track(vec![1.0; 16_000], 16_000, 16_000);
        track.position = 4_000.0;
        track.playing = false;
        let mut out = vec![1.0_f32; 1_000];
        track.fill(&mut out, 1);
        assert!(out.iter().all(|sample| *sample == 0.0));
        assert_eq!(track.position_ms(), 250);
    }

    #[test]
    fn pause_fades_out_over_eight_ms_then_is_silent() {
        let mut track = track(vec![1.0; 16_000], 16_000, 16_000);
        track.pause();
        assert!(track.playing, "the fade still sounds");
        let mut out = vec![0.0_f32; 400];
        track.fill(&mut out, 1);
        let fade = 16_000 * FADE_MS as usize / 1000;
        assert_eq!(out[0], 1.0);
        assert!(out.windows(2).take(fade).all(|pair| pair[1] < pair[0]));
        assert!(out[fade - 1] > 0.0 && out[fade - 1] < 0.01);
        assert!(out[fade..].iter().all(|sample| *sample == 0.0));
        assert!(!track.playing);

        let mut idle = super::tests::track(vec![1.0; 100], 16_000, 0);
        idle.pause();
        assert!(!idle.playing, "with no output open, the stop is at once");
    }

    #[test]
    fn the_end_stops_the_track_and_the_rest_of_the_buffer_is_silent() {
        let mut track = track(vec![1.0; 100], 16_000, 16_000);
        let mut out = vec![0.0_f32; 300];
        track.fill(&mut out, 1);
        assert!(!track.playing);
        assert_eq!(track.position, 100.0);
        assert!(out[..100].iter().all(|sample| *sample == 1.0));
        assert!(out[100..].iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn a_file_decodes_to_mono_with_its_duration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write_ramp(&path, 16_000, 1, 32_000);
        let player = Player::open(&path).unwrap();
        assert_eq!(player.duration_ms(), 2_000);
        assert_eq!(player.position_ms(), 0);
        assert!(!player.is_playing());

        let stereo = dir.path().join("b.wav");
        write_ramp(&stereo, 8_000, 2, 8_000);
        assert_eq!(Player::open(&stereo).unwrap().duration_ms(), 1_000);
    }

    #[test]
    fn seek_moves_the_position_and_clamps_to_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write_ramp(&path, 16_000, 1, 32_000);
        let mut player = Player::open(&path).unwrap();
        player.seek_ms(1_000);
        assert_eq!(player.position_ms(), 1_000);
        player.seek_ms(60_000);
        assert_eq!(player.position_ms(), 2_000);
        player.seek_ms(0);
        assert_eq!(player.position_ms(), 0);
        assert!(!player.is_playing());
    }

    #[test]
    fn samples_in_memory_play_like_a_file() {
        let mut player = Player::from_samples(24_000, vec![0.1; 12_000]).unwrap();
        player.silent = true;
        assert_eq!(player.duration_ms(), 500);
        player.play();
        assert!(player.is_playing());
        assert!(Player::from_samples(0, vec![0.1]).is_err());
    }

    #[test]
    fn appended_audio_plays_on_from_where_the_track_ran_out() {
        let mut player = Player::from_samples(1_000, vec![0.1; 500]).unwrap();
        player.silent = true;
        {
            let mut track = lock(&player.track);
            track.out_rate = 1_000;
            track.playing = true;
            track.fill(&mut [0.0_f32; 600], 1);
            assert!(!track.playing, "the track ran out");
        }
        player.append(&[0.2; 1_500]);
        assert_eq!(player.duration_ms(), 2_000);
        player.play();
        assert_eq!(
            player.position_ms(),
            500,
            "play goes on, not from the start"
        );
        let mut out = [0.0_f32; 4];
        lock(&player.track).fill(&mut out, 1);
        assert_eq!(out, [0.2; 4]);
    }

    #[test]
    fn a_written_wav_reads_back_as_the_same_samples() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("speech.wav");
        let samples: Vec<f32> = (0..2_400)
            .map(|index| (index as f32 / 2_400.0) - 0.5)
            .collect();
        write_wav(&path, 24_000, &samples).unwrap();
        assert!(!dir.path().join("speech.wav.part").exists());
        let (read, rate) = decode(&path).unwrap();
        assert_eq!(rate, 24_000);
        assert_eq!(read.len(), samples.len());
        assert!(read.iter().zip(&samples).all(|(a, b)| (a - b).abs() < 1e-3));

        let missing = dir.path().join("no-folder").join("speech.wav");
        assert!(write_wav(&missing, 24_000, &samples).is_err());
    }

    #[test]
    fn a_file_that_is_not_a_wav_is_an_error_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.wav");
        std::fs::write(&path, b"not audio").unwrap();
        assert!(Player::open(&path).is_err());
        assert!(Player::open(&dir.path().join("missing.wav")).is_err());
    }
}
