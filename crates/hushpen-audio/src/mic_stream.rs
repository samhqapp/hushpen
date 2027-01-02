//! The microphone stream, kept ready so a recording starts at once.
//!
//! Opening a stream takes about a second on PulseAudio, and the audio of that second can never
//! be recovered. A [`MicHub`] therefore opens the stream ahead of time and leaves it paused
//! (a paused stream sends nothing and shows no microphone in use). Starting a recording only
//! resumes it. A start that finds no ready stream queues behind the open: the caller never
//! waits, and a failed open is reported through the session's event sink.
//!
//! Not every sound system can rest: a stream of ALSA runs from the open on. There the thread
//! waits for the first recording before it opens the stream, and closes it after each one.
//!
//! A stream that reports a failure (an error callback, a stall, a removed device) is torn
//! down, so the next recording opens a fresh one instead of reusing a dead audio unit. A
//! stream that only delivered exact zeros is not reported (a muted microphone does the same,
//! and that run ends as "no speech"), but it is not reused either.
//!
//! A recording can start while the one before it is still stopping. The stream then keeps
//! playing for the new session, and the old one goes on hearing it until its stop has the
//! audio the host still held, so neither file loses the words around the change.
//!
//! One thread owns each stream, because streams are not `Send` on every host.

use crate::capture::{CaptureEvent, EventSink, Msg, Source};
use crate::devices::DEFAULT_ID;
use crate::error::CaptureError;
use crate::packet::{Packet, Pool};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, DeviceId, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize,
};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// How long a recording may get no callbacks at all before the capture counts as lost. A
/// PulseAudio virtual source sends nothing while no one plays into it, so this is long; a
/// removed device is caught by the device poll.
const STALL_LIMIT: Duration = Duration::from_secs(10);
/// How often the thread checks that the device it opened still exists.
const DEVICE_POLL: Duration = Duration::from_secs(1);
/// How long the input may deliver nothing but exact zeros before the stream is not trusted
/// for another recording. A wedged audio unit delivers zeros, and so does a muted microphone;
/// the two cannot be told apart from the samples, so the run itself is never failed.
const DEAD_SILENCE_LIMIT: Duration = Duration::from_secs(4);
const MIC_STOP_TIMEOUT: Duration = Duration::from_millis(1500);
/// How often the thread looks for a command.
const COMMAND_WAIT: Duration = Duration::from_millis(250);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Change both recipients under one lock so handover cannot duplicate a packet
/// or skip the last packet of a recording.
#[derive(Default)]
struct Destinations {
    session: Option<(Sender<Msg>, EventSink)>,
    /// Sessions that handed the stream to a newer one and still take its audio until they
    /// detach, by attachment id.
    tails: Vec<(u64, Sender<Msg>)>,
}

#[derive(Default)]
pub(crate) struct Route {
    destinations: Mutex<Destinations>,
    failed: AtomicBool,
    /// Set when the stream reported a failure: the mic thread then tears the stream down, so
    /// the next recording opens a fresh one instead of reusing a dead one.
    broken: AtomicBool,
    /// The current run of exact-zero input, in milliseconds.
    zero_ms: AtomicU64,
    /// Set while the current zero run is past `DEAD_SILENCE_LIMIT`. Real audio clears it, so a
    /// microphone that was muted and then spoke into stays in use.
    dead_input: AtomicBool,
}

impl Route {
    fn attach(&self, attachment: &Attachment) {
        self.start(&mut lock(&self.destinations), attachment);
    }

    fn start(&self, destinations: &mut Destinations, attachment: &Attachment) {
        destinations.session = Some((attachment.tx.clone(), Arc::clone(&attachment.sink)));
        self.failed.store(false, Ordering::SeqCst);
        self.broken.store(false, Ordering::SeqCst);
        self.zero_ms.store(0, Ordering::SeqCst);
        self.dead_input.store(false, Ordering::SeqCst);
    }

    /// Gives the stream to `next` while `previous` keeps hearing it until it detaches.
    fn hand_over(&self, previous: &Attachment, next: &Attachment) {
        let mut destinations = lock(&self.destinations);
        destinations.tails.push((previous.id, previous.tx.clone()));
        self.start(&mut destinations, next);
    }

    /// Ends the running session and gives the stream back to `previous`, which loses nothing.
    fn give_back(&self, previous: &Attachment) {
        let mut destinations = lock(&self.destinations);
        destinations.session = Some((previous.tx.clone(), Arc::clone(&previous.sink)));
        destinations
            .tails
            .retain(|(owner, _)| *owner != previous.id);
    }

    fn drop_tail(&self, id: u64) {
        lock(&self.destinations)
            .tails
            .retain(|(owner, _)| *owner != id);
    }

    fn detach(&self) {
        lock(&self.destinations).session = None;
    }

    pub(crate) fn frames(&self, rate: u32, channels: u16, data: impl Into<Packet>) {
        let data = data.into();
        if data.is_empty() {
            return;
        }
        if data.iter().all(|sample| *sample == 0.0) {
            let ms = data.len() as u64 * 1000 / (u64::from(rate) * u64::from(channels)).max(1);
            if self.zero_ms.fetch_add(ms, Ordering::SeqCst) + ms
                >= DEAD_SILENCE_LIMIT.as_millis() as u64
            {
                self.dead_input.store(true, Ordering::SeqCst);
            }
        } else {
            self.zero_ms.store(0, Ordering::SeqCst);
            self.dead_input.store(false, Ordering::SeqCst);
        }
        let at = Instant::now();
        let frames = |data| Msg::Frames {
            source: Source::Mic,
            rate,
            channels,
            data,
            at,
        };
        let destinations = lock(&self.destinations);
        for (_, tx) in &destinations.tails {
            let _ = tx.send(frames(data.clone()));
        }
        if let Some((tx, _)) = &destinations.session {
            let _ = tx.send(frames(data));
        }
    }

    /// Whether the stream reported a failure. The mic thread tears such a stream down.
    pub(crate) fn broken(&self) -> bool {
        self.broken.load(Ordering::SeqCst)
    }

    /// Whether the input ended the session in a run of nothing but exact zeros.
    fn ended_on_dead_input(&self) -> bool {
        self.dead_input.load(Ordering::SeqCst)
    }

    /// Reports one failure per session, and marks the stream broken: a stream whose audio
    /// unit failed is never reused.
    pub(crate) fn report(&self, error: CaptureError) {
        let sink = lock(&self.destinations)
            .session
            .as_ref()
            .map(|(_, sink)| Arc::clone(sink));
        if let Some(sink) = sink
            && !self.failed.swap(true, Ordering::SeqCst)
        {
            log::warn!("{error}");
            sink(CaptureEvent::Error(error));
        }
        self.broken.store(true, Ordering::SeqCst);
    }
}

/// A stream that can be resumed and paused.
pub(crate) trait Playable {
    fn play(&self) -> Result<(), CaptureError>;
    fn pause(&self) -> Result<(), CaptureError>;
}

pub(crate) struct Opened {
    pub stream: Box<dyn Playable>,
    /// The device the stream reads, to notice when it goes away.
    pub device: Option<String>,
}

/// What the mic thread needs from the audio system. The hub builds one on the thread that
/// uses it.
pub(crate) trait Backend {
    /// Whether an open stream can rest, with the microphone off.
    fn rests(&mut self) -> bool;
    /// Opens a paused stream for `selection` that sends its audio to `route`.
    fn open(
        &mut self,
        selection: &str,
        route: &Arc<Route>,
        last_data: &Arc<AtomicU64>,
        epoch: Instant,
    ) -> Result<Opened, CaptureError>;
    /// The device `selection` names right now, if there is one.
    fn resolve(&mut self, selection: &str) -> Option<String>;
    fn present(&mut self, device: &str) -> bool;
}

type Factory = Arc<dyn Fn() -> Box<dyn Backend> + Send + Sync>;

/// Numbers the attachments, so a late stop of one session never ends the next one's use.
static NEXT_ATTACHMENT: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Attachment {
    id: u64,
    tx: Sender<Msg>,
    sink: EventSink,
    done: Sender<()>,
}

impl Attachment {
    fn fail(self, error: CaptureError) {
        log::warn!("{error}");
        (self.sink)(CaptureEvent::StartFailed(error));
        let _ = self.done.send(());
    }
}

pub(crate) enum Command {
    Attach(Attachment),
    /// Ends the use of the attachment with this id.
    Detach(u64),
    Close,
}

/// Ends a session's use of the stream.
pub(crate) struct MicHandle {
    pub(crate) id: u64,
    pub(crate) stop: Sender<Command>,
    pub(crate) done: Receiver<()>,
}

impl MicHandle {
    /// Waits briefly. A host that hangs while pausing a stream must not hang the app; the
    /// thread is left to finish on its own.
    pub(crate) fn shut_down(self) {
        let _ = self.stop.send(Command::Detach(self.id));
        let _ = self.done.recv_timeout(MIC_STOP_TIMEOUT);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Opening,
    Ready,
    Dead,
}

struct Warm {
    selection: String,
    commands: Sender<Command>,
    phase: Arc<Mutex<Phase>>,
}

impl Warm {
    fn usable_for(&self, selection: &str) -> bool {
        self.selection == selection && *lock(&self.phase) != Phase::Dead
    }
}

pub struct MicHub {
    slot: Mutex<Option<Warm>>,
    factory: Factory,
}

impl Default for MicHub {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MicHub {
    fn drop(&mut self) {
        if let Some(warm) = lock(&self.slot).take() {
            let _ = warm.commands.send(Command::Close);
        }
    }
}

impl MicHub {
    pub fn new() -> Self {
        Self::with_factory(Arc::new(|| Box::new(CpalBackend::default())))
    }

    pub(crate) fn with_factory(factory: Factory) -> Self {
        Self {
            slot: Mutex::new(None),
            factory,
        }
    }

    /// Opens the stream for `device` (`"default"` or a device id) and leaves it paused. Returns
    /// at once.
    pub fn warm(&self, device: &str) {
        let mut slot = lock(&self.slot);
        if let Err(error) = self.ensure(&mut slot, device) {
            log::warn!("{error}");
        }
    }

    fn ensure<'a>(
        &self,
        slot: &'a mut Option<Warm>,
        selection: &str,
    ) -> Result<&'a Warm, CaptureError> {
        if !slot.as_ref().is_some_and(|warm| warm.usable_for(selection)) {
            if let Some(old) = slot.take() {
                let _ = old.commands.send(Command::Close);
            }
            *slot = Some(self.spawn(selection)?);
        }
        slot.as_ref()
            .ok_or_else(|| CaptureError::failed("no microphone thread"))
    }

    fn spawn(&self, selection: &str) -> Result<Warm, CaptureError> {
        let (commands, queue) = mpsc::channel();
        let phase = Arc::new(Mutex::new(Phase::Opening));
        let factory = Arc::clone(&self.factory);
        let wanted = selection.to_owned();
        let thread_phase = Arc::clone(&phase);
        thread::Builder::new()
            .name("hushpen-mic".into())
            .spawn(move || run(&wanted, &queue, &thread_phase, &factory))?;
        Ok(Warm {
            selection: selection.to_owned(),
            commands,
            phase,
        })
    }

    /// Starts feeding `tx` from the stream. Returns at once, whether or not the stream is open
    /// yet. An open that fails reaches `sink` as [`CaptureEvent::StartFailed`].
    pub(crate) fn attach(
        &self,
        selection: &str,
        tx: &Sender<Msg>,
        sink: &EventSink,
    ) -> Result<MicHandle, CaptureError> {
        let mut slot = lock(&self.slot);
        for _ in 0..2 {
            let warm = self.ensure(&mut slot, selection)?;
            let (done, done_rx) = mpsc::channel();
            let id = NEXT_ATTACHMENT.fetch_add(1, Ordering::SeqCst);
            let attachment = Attachment {
                id,
                tx: tx.clone(),
                sink: Arc::clone(sink),
                done,
            };
            // The thread sets `Dead` under this lock, and answers every command that came
            // before it did, so a start is never left waiting on a thread that is gone.
            let phase = lock(&warm.phase);
            let sent =
                *phase != Phase::Dead && warm.commands.send(Command::Attach(attachment)).is_ok();
            drop(phase);
            if sent {
                return Ok(MicHandle {
                    id,
                    stop: warm.commands.clone(),
                    done: done_rx,
                });
            }
            *slot = None;
        }
        Err(CaptureError::unavailable("the microphone did not start"))
    }
}

fn now_ms(epoch: Instant) -> u64 {
    epoch.elapsed().as_millis() as u64
}

/// The thread of one microphone, until it changes or the hub lets it go.
fn run(selection: &str, queue: &Receiver<Command>, phase: &Mutex<Phase>, factory: &Factory) {
    let mut backend = factory();
    if backend.rests() {
        return serve(selection, queue, phase, &mut *backend, None);
    }
    // One stream for each recording. A start that comes while the last one closes waits here.
    while *lock(phase) != Phase::Dead {
        match queue.recv() {
            Ok(Command::Attach(first)) => {
                serve(selection, queue, phase, &mut *backend, Some(first));
            }
            Ok(Command::Detach(_)) => {}
            Ok(Command::Close) | Err(_) => return,
        }
    }
}

/// Opens one stream paused, then resumes and pauses it on command until the device changes or the
/// hub lets it go. With a `first` recording the stream cannot rest: it starts with that one and
/// closes after the last one.
fn serve(
    selection: &str,
    queue: &Receiver<Command>,
    phase: &Mutex<Phase>,
    backend: &mut dyn Backend,
    mut first: Option<Attachment>,
) {
    let rests = first.is_none();
    let epoch = Instant::now();
    let last_data = Arc::new(AtomicU64::new(0));
    let route = Arc::new(Route::default());
    let Opened { stream, device } = match backend.open(selection, &route, &last_data, epoch) {
        Ok(opened) => opened,
        Err(error) => {
            retire(phase, queue, &error);
            if let Some(attachment) = first {
                attachment.fail(error);
            }
            return;
        }
    };
    *lock(phase) = Phase::Ready;
    let mut attached: Option<Attachment> = None;
    // Sessions that a newer one took the stream from while they were still stopping.
    let mut handed: Vec<Attachment> = Vec::new();
    let mut next_poll = Instant::now() + DEVICE_POLL;
    loop {
        let command = match first.take() {
            Some(attachment) => Ok(Command::Attach(attachment)),
            None => queue.recv_timeout(COMMAND_WAIT),
        };
        match command {
            Ok(Command::Attach(attachment)) if attached.is_some() => {
                // The stream is playing already, so the new session starts at once.
                if let Some(previous) = attached.take() {
                    route.hand_over(&previous, &attachment);
                    handed.push(previous);
                }
                (attachment.sink)(CaptureEvent::Started);
                attached = Some(attachment);
            }
            Ok(Command::Attach(attachment)) => {
                route.attach(&attachment);
                last_data.store(now_ms(epoch), Ordering::SeqCst);
                match stream.play() {
                    Ok(()) => {
                        (attachment.sink)(CaptureEvent::Started);
                        attached = Some(attachment);
                    }
                    Err(error) => {
                        route.detach();
                        attachment.fail(error.clone());
                        return retire(phase, queue, &error);
                    }
                }
            }
            Ok(Command::Detach(id)) if attached.as_ref().is_none_or(|live| live.id != id) => {
                if let Some(at) = handed.iter().position(|previous| previous.id == id) {
                    route.drop_tail(id);
                    let _ = handed.swap_remove(at).done.send(());
                }
            }
            Ok(Command::Detach(_)) => {
                if let Some(attachment) = attached.take() {
                    if let Some(previous) = handed.pop() {
                        // An older session, such as a recorded call, goes on hearing the
                        // stream, so it takes it back.
                        route.give_back(&previous);
                        attached = Some(previous);
                        let _ = attachment.done.send(());
                        continue;
                    }
                    if !rests {
                        route.detach();
                        drop(stream);
                        let _ = attachment.done.send(());
                        return;
                    }
                    let paused = stream.pause();
                    route.detach();
                    let unfit = match paused {
                        Err(error) => {
                            log::warn!("{error}");
                            Some(error)
                        }
                        Ok(()) if route.ended_on_dead_input() => {
                            log::warn!(
                                "the microphone sent only silence; it opens again for the next recording"
                            );
                            Some(CaptureError::unavailable(
                                "the microphone sent only silence",
                            ))
                        }
                        Ok(()) => None,
                    };
                    if let Some(error) = unfit {
                        // Dead before the caller hears `done`, so a start that follows opens a
                        // fresh stream.
                        retire(phase, queue, &error);
                        let _ = attachment.done.send(());
                        return;
                    }
                    let _ = attachment.done.send(());
                }
            }
            Ok(Command::Close) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if Instant::now() < next_poll {
            continue;
        }
        next_poll = Instant::now() + DEVICE_POLL;
        if route.broken() {
            // The stream reported a failure (an error callback, a stall, a removed device): it
            // is broken for good, so stop it and let the next recording open a fresh one.
            let _ = stream.pause();
            route.detach();
            retire(
                phase,
                queue,
                &CaptureError::unavailable("the microphone stream failed"),
            );
            if let Some(attachment) = attached.take() {
                let _ = attachment.done.send(());
            }
            return;
        }
        if attached.is_some() {
            let silent_for = epoch
                .elapsed()
                .saturating_sub(Duration::from_millis(last_data.load(Ordering::SeqCst)));
            if silent_for > STALL_LIMIT {
                route.report(CaptureError::unavailable(
                    "the microphone stopped sending audio",
                ));
            } else if let Some(device) = &device
                && !backend.present(device)
            {
                // PulseAudio moves a stream to another source when its source goes away, so
                // the stream itself never reports the loss.
                route.report(CaptureError::unavailable("the microphone was removed"));
            }
        } else if backend.resolve(selection) != device {
            // The device went away, or the system default moved: open again at the next use.
            return retire(
                phase,
                queue,
                &CaptureError::unavailable("the microphone changed"),
            );
        }
    }
}

/// Marks the stream dead and answers the starts that were already queued with the reason.
fn retire(phase: &Mutex<Phase>, queue: &Receiver<Command>, error: &CaptureError) {
    *lock(phase) = Phase::Dead;
    while let Ok(command) = queue.try_recv() {
        if let Command::Attach(attachment) = command {
            attachment.fail(error.clone());
        }
    }
}

/// The real microphones, through cpal.
#[derive(Default)]
struct CpalBackend {
    host: Option<Arc<cpal::Host>>,
}

impl CpalBackend {
    fn host(&mut self) -> &cpal::Host {
        self.host.get_or_insert_with(crate::host::default_host)
    }

    fn device(&mut self, selection: &str) -> Result<cpal::Device, CaptureError> {
        find_device(self.host(), selection)
    }
}

impl Backend for CpalBackend {
    fn rests(&mut self) -> bool {
        #[cfg(target_os = "linux")]
        return self.host().id() != cpal::HostId::Alsa;
        #[cfg(not(target_os = "linux"))]
        true
    }

    fn open(
        &mut self,
        selection: &str,
        route: &Arc<Route>,
        last_data: &Arc<AtomicU64>,
        epoch: Instant,
    ) -> Result<Opened, CaptureError> {
        let device = self.device(selection)?;
        let (device, config) =
            crate::host::with_config(self.host(), device, |device| device.default_input_config())?;
        let stream = build_stream(&device, &config, route, last_data, epoch)?;
        Ok(Opened {
            stream: Box::new(CpalStream(stream)),
            device: device.id().ok().map(|id| id.to_string()),
        })
    }

    fn resolve(&mut self, selection: &str) -> Option<String> {
        self.device(selection)
            .ok()
            .and_then(|device| device.id().ok())
            .map(|id| id.to_string())
    }

    fn present(&mut self, device: &str) -> bool {
        let asked = Instant::now();
        let found = self.host().input_devices().map(|devices| {
            devices
                .filter_map(|found| found.id().ok())
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
        });
        log::info!("LOOK for {device}: {found:?} in {:?}", asked.elapsed());
        found.map_or(true, |found| found.iter().any(|id| id == device))
    }
}

struct CpalStream(cpal::Stream);

impl Playable for CpalStream {
    fn play(&self) -> Result<(), CaptureError> {
        Ok(self.0.play()?)
    }

    fn pause(&self) -> Result<(), CaptureError> {
        Ok(self.0.pause()?)
    }
}

/// Finds the cpal device for a saved id. `"default"` follows the system.
fn find_device(host: &cpal::Host, selection: &str) -> Result<cpal::Device, CaptureError> {
    if selection.is_empty() || selection == DEFAULT_ID {
        return host
            .default_input_device()
            .ok_or_else(|| CaptureError::unavailable("no default microphone"));
    }
    let id = DeviceId::from_str(selection)
        .map_err(|error| CaptureError::unavailable(format!("bad device id: {error}")))?;
    host.device_by_id(&id)
        .ok_or_else(|| CaptureError::unavailable(format!("microphone {selection} is not there")))
}

fn build_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    route: &Arc<Route>,
    last_data: &Arc<AtomicU64>,
    epoch: Instant,
) -> Result<cpal::Stream, CaptureError> {
    let build = |stream_config: StreamConfig| match config.sample_format() {
        SampleFormat::F32 => typed::<f32>(device, stream_config, route, last_data, epoch),
        SampleFormat::I16 => typed::<i16>(device, stream_config, route, last_data, epoch),
        SampleFormat::U16 => typed::<u16>(device, stream_config, route, last_data, epoch),
        SampleFormat::I32 => typed::<i32>(device, stream_config, route, last_data, epoch),
        other => Err(CaptureError::failed(format!(
            "unsupported microphone sample format {other:?}"
        ))),
    };
    // PulseAudio hands out about 2 s per callback unless a size is requested, which would
    // delay the level meter and look like a stalled microphone.
    let mut stream_config = config.config();
    if let SupportedBufferSize::Range { min, max } = *config.buffer_size() {
        stream_config.buffer_size = BufferSize::Fixed((config.sample_rate() / 50).clamp(min, max));
        if let Ok(stream) = build(stream_config) {
            return Ok(stream);
        }
        stream_config.buffer_size = BufferSize::Default;
    }
    build(stream_config)
}

fn typed<T>(
    device: &cpal::Device,
    config: StreamConfig,
    route: &Arc<Route>,
    last_data: &Arc<AtomicU64>,
    epoch: Instant,
) -> Result<cpal::Stream, CaptureError>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let (rate, channels) = (config.sample_rate, config.channels);
    let sink = Arc::clone(route);
    let last_data = Arc::clone(last_data);
    let on_error = Arc::clone(route);
    let pool = Pool::new();
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _| {
            last_data.store(now_ms(epoch), Ordering::SeqCst);
            let mut packet = pool.take();
            packet
                .samples
                .extend(data.iter().map(|sample| sample.to_sample::<f32>()));
            sink.frames(rate, channels, packet);
        },
        move |error| {
            if crate::host::stream_goes_on(&error) {
                log::debug!("microphone stream: {error}");
            } else {
                on_error.report(error.into());
            }
        },
        None,
    )?;
    Ok(stream)
}

#[cfg(test)]
mod tests;
