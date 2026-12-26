//! WASAPI loopback, of one process tree or of everything except Hushpen's own sounds.
#![allow(unsafe_code)]

use super::Scope;
use crate::capture::{Msg, Source};
use crate::error::CaptureError;
use crate::packet::Pool;
use std::mem::{ManuallyDrop, size_of};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    CloseHandle, E_ABORT, ERROR_TIMEOUT, HANDLE, WAIT_FAILED, WAIT_OBJECT_0,
};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, PROCESS_LOOPBACK_MODE,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{IUnknown, Interface, Ref, implement};

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
const FRAME_BYTES: u16 = CHANNELS * 4;
/// `WAVE_FORMAT_IEEE_FLOAT`.
const FLOAT: u16 = 3;
/// The buffer Windows keeps, in units of 100 ns: 200 ms.
const BUFFER: i64 = 2_000_000;
const WAIT_MS: u32 = 100;
const RETRY: Duration = Duration::from_millis(WAIT_MS as u64);
/// Return to the stop and device checks even if packets keep arriving.
const PACKETS_PER_WAKE: usize = 64;
/// How often the default output is looked up, to follow a headset that connects.
const DEVICE_POLL: Duration = Duration::from_secs(1);

pub(super) fn supported() -> bool {
    true
}

/// A synchronous driver call can outlast cancellation. Let the WAV writer
/// finish after two seconds even if WASAPI is still releasing the endpoint.
pub(super) fn wait_for_exit(thread: &std::thread::JoinHandle<()>) -> bool {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: the borrowed join handle owns this thread handle for the entire wait.
    unsafe { WaitForSingleObject(HANDLE(thread.as_raw_handle()), 2_000) == WAIT_OBJECT_0 }
}

fn failed(error: windows::core::Error) -> CaptureError {
    CaptureError::unavailable(format!("the computer's sound: {error}"))
}

/// COM on this thread.
pub(super) struct Com;

impl Com {
    pub(super) fn new() -> Result<Self, CaptureError> {
        // SAFETY: a successful call is balanced by the drop, on the same thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(failed)?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: `new` initialized COM on this thread.
        unsafe { CoUninitialize() };
    }
}

struct Wake(HANDLE);

impl Drop for Wake {
    fn drop(&mut self) {
        // SAFETY: this value owns the handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub(super) struct Stream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    wake: Wake,
    /// The one output this stream reads, where it cannot follow the programs.
    device: Option<String>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the client is live. A stream that already failed cannot stop, which is fine.
        let _ = unsafe { self.client.Stop() };
    }
}

fn open(scope: Scope, stop: &AtomicBool) -> Result<Stream, CaptureError> {
    if stop.load(Ordering::SeqCst) {
        return Err(failed(E_ABORT.into()));
    }
    match scope {
        Scope::Program(id) => {
            process_client(id, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, stop)
                .and_then(|client| start(client, None))
        }
        Scope::Computer => computer(stop),
    }
    .map_err(failed)
}

/// Everything the computer plays except this app, so Hushpen's cues and Read aloud are not in
/// the other side of a call. A Windows that cannot leave a program out gives the default output.
fn computer(stop: &AtomicBool) -> windows::core::Result<Stream> {
    // The first way also opens on a PC with no output, and would record only silence.
    let (client, device) = output_client()?;
    process_client(
        std::process::id(),
        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
        stop,
    )
    .and_then(|others| start(others, None))
    .or_else(|error| {
        if stop.load(Ordering::SeqCst) {
            return Err(error);
        }
        log::info!("the computer's sound includes Hushpen's own: {error}");
        start(client, Some(device))
    })
}

fn default_output() -> windows::core::Result<(windows::Win32::Media::Audio::IMMDevice, String)> {
    // SAFETY: COM runs on this thread, and the id is task memory that is freed once.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let id = device.GetId()?;
        let name = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0.cast()));
        Ok((device, name))
    }
}

fn output_client() -> windows::core::Result<(IAudioClient, String)> {
    let (device, name) = default_output()?;
    // SAFETY: the device is live on this thread.
    Ok((unsafe { device.Activate(CLSCTX_ALL, None)? }, name))
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(
        &self,
        _operation: Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// The sound of process `id` and its children, or of every other program.
fn process_client(
    id: u32,
    mode: PROCESS_LOOPBACK_MODE,
    stop: &AtomicBool,
) -> windows::core::Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: id,
                ProcessLoopbackMode: mode,
            },
        },
    };
    // The blob points at `params`. Nothing may free it, so the value is never dropped.
    let request = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: (&raw mut params).cast(),
                    },
                },
            }),
        },
    });
    let (done, finished) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(done).into();
    // SAFETY: `request` and `params` outlive the wait below, and the handler is agile, as
    // every object of `implement` is.
    let operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*request),
            &handler,
        )?
    };
    // Windows reads the request during the call; the wait is for its answer.
    wait_for_activation(&finished, stop)?;
    let mut result = windows::core::HRESULT(0);
    let mut client: Option<IUnknown> = None;
    // SAFETY: both out pointers are live and ActivateCompleted has signalled.
    unsafe { operation.GetActivateResult(&mut result, &mut client)? };
    result.ok()?;
    client
        .ok_or_else(windows::core::Error::empty)?
        .cast::<IAudioClient>()
}

fn wait_for_activation(
    finished: &mpsc::Receiver<()>,
    stop: &AtomicBool,
) -> windows::core::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !stop.load(Ordering::SeqCst) {
        let left = deadline.saturating_duration_since(Instant::now());
        match finished.recv_timeout(RETRY.min(left)) {
            Ok(()) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) if left.is_zero() => {
                return Err(ERROR_TIMEOUT.into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    Err(E_ABORT.into())
}

fn start(client: IAudioClient, device: Option<String>) -> windows::core::Result<Stream> {
    let format = WAVEFORMATEX {
        wFormatTag: FLOAT,
        nChannels: CHANNELS,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * u32::from(FRAME_BYTES),
        nBlockAlign: FRAME_BYTES,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    // SAFETY: the client is live, the format outlives the call, and `Stream` keeps the event
    // open as long as the client uses it.
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            BUFFER,
            0,
            &format,
            None,
        )?;
        let wake = Wake(CreateEventW(None, false, false, None)?);
        client.SetEventHandle(wake.0)?;
        let capture = client.GetService()?;
        client.Start()?;
        Ok(Stream {
            client,
            capture,
            wake,
            device,
        })
    }
}

/// The clock of the packets, in units of 100 ns.
fn packet_clock() -> u64 {
    let (mut count, mut frequency) = (0, 0);
    // SAFETY: both out pointers are live. These calls cannot fail since Windows XP.
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    (i128::from(count) * 10_000_000 / i128::from(frequency.max(1))) as u64
}

/// Opens the program's sound or the whole output on this thread, and records until `stop`.
pub(super) fn record(
    program: Option<u32>,
    tx: &Sender<Msg>,
    stop: &AtomicBool,
    opened: &Sender<Result<Scope, CaptureError>>,
) -> Result<(), CaptureError> {
    let _com = Com::new()?;
    let (stream, scope) = super::first_that_opens(program, |scope| open(scope, stop))?;
    let _ = opened.send(Ok(scope));
    let mut next_poll = Instant::now() + DEVICE_POLL;
    let pool = Pool::new();
    let last = follow(
        stream,
        scope,
        stop,
        |scope| open(scope, stop),
        |stream| {
            // SAFETY: the stream owns the event.
            if unsafe { WaitForSingleObject(stream.wake.0, WAIT_MS) } == WAIT_FAILED {
                return false;
            }
            if let Err(error) = drain(&stream.capture, tx, &pool) {
                log::info!("the computer's sound broke off and opens again: {error}");
                return false;
            }
            if let Some(device) = &stream.device
                && Instant::now() >= next_poll
            {
                next_poll = Instant::now() + DEVICE_POLL;
                return default_output().is_ok_and(|(_, now)| now == *device);
            }
            true
        },
    );
    if let Some(stream) = last {
        let _ = drain(&stream.capture, tx, &pool);
    }
    Ok(())
}

/// Release an invalid client before trying to replace it. Once a program is
/// selected, a reconnect must never widen the recording to the whole PC.
fn follow<T>(
    stream: T,
    scope: Scope,
    stop: &AtomicBool,
    mut reopen: impl FnMut(Scope) -> Result<T, CaptureError>,
    mut read: impl FnMut(&T) -> bool,
) -> Option<T> {
    let mut current = Some(stream);
    while !stop.load(Ordering::SeqCst) {
        if let Some(stream) = &current {
            if !read(stream) {
                current = None;
            }
        } else {
            // The file clock fills the gap between headsets with silence.
            std::thread::sleep(RETRY);
            if !stop.load(Ordering::SeqCst) {
                current = reopen(scope).ok();
            }
        }
    }
    current
}

fn drain(
    capture: &IAudioCaptureClient,
    tx: &Sender<Msg>,
    pool: &Pool,
) -> windows::core::Result<()> {
    // SAFETY: the client is live. A buffer holds `frames` frames of the format from `start`
    // until it is released, and is copied before that.
    unsafe {
        for _ in 0..PACKETS_PER_WAKE {
            if capture.GetNextPacketSize()? == 0 {
                break;
            }
            let (mut data, mut frames, mut flags, mut clock) = (std::ptr::null_mut(), 0, 0, 0);
            capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut clock))?;
            let count = frames as usize * usize::from(CHANNELS);
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let mut packet = pool.take();
            if silent || data.is_null() {
                packet.samples.resize(count, 0.0);
            } else {
                packet
                    .samples
                    .extend_from_slice(std::slice::from_raw_parts(data.cast::<f32>(), count));
            }
            capture.ReleaseBuffer(frames)?;
            if count == 0 {
                continue;
            }
            // The clock names the first frame, and the file wants the time after the last one.
            let age = Duration::from_nanos(packet_clock().saturating_sub(clock) * 100);
            let length = Duration::from_secs_f64(f64::from(frames) / f64::from(RATE));
            let now = Instant::now();
            let at = if clock == 0 || age > Duration::from_secs(5) {
                now
            } else {
                now.checked_sub(age).unwrap_or(now) + length
            };
            let _ = tx.send(Msg::Frames {
                source: Source::Mic,
                rate: RATE,
                channels: CHANNELS,
                data: packet,
                at,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::f64::consts::TAU;

    const TONE: f64 = 1_234.0;
    /// About -60 dB, which nobody hears.
    const VOLUME: f32 = 0.001;

    #[test]
    fn a_disconnected_stream_is_released_before_retrying_the_same_scope() {
        use std::rc::Rc;
        for scope in [Scope::Program(42), Scope::Computer] {
            let stop = AtomicBool::new(false);
            let old = Rc::new("old");
            let closed = Rc::downgrade(&old);
            let mut attempts = 0;
            let mut heard = Vec::new();
            let last = follow(
                old,
                scope,
                &stop,
                |wanted| {
                    assert!(closed.upgrade().is_none());
                    assert_eq!(wanted, scope);
                    attempts += 1;
                    match attempts {
                        1 => Err(CaptureError::unavailable("between headsets")),
                        2 => Ok(Rc::new("new")),
                        _ => panic!("reopened a working stream"),
                    }
                },
                |stream| {
                    heard.push(**stream);
                    if **stream == "old" {
                        return false;
                    }
                    stop.store(true, Ordering::SeqCst);
                    true
                },
            );
            assert_eq!(heard, ["old", "new"]);
            assert_eq!(*last.unwrap(), "new");
        }
    }

    #[test]
    fn stopping_during_reactivation_needs_no_windows_callback() {
        use std::sync::Arc;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let (opening, started) = mpsc::channel();
        let (done, ended) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let (_handler, pending) = mpsc::channel();
            let last = follow(
                (),
                Scope::Computer,
                &stopped,
                |_| {
                    opening.send(()).unwrap();
                    let error = wait_for_activation(&pending, &stopped).unwrap_err();
                    assert_eq!(error.code(), E_ABORT);
                    Err(failed(error))
                },
                |_| false,
            );
            assert!(last.is_none());
            done.send(()).unwrap();
        });
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        stop.store(true, Ordering::SeqCst);
        ended
            .recv_timeout(Duration::from_secs(2))
            .expect("stop waited for activation");
        worker.join().unwrap();
    }

    /// How loud the test tone is in one second of `scope`.
    fn tone_in(scope: Scope) -> f64 {
        let stream = open(scope, &AtomicBool::new(false)).unwrap();
        let (tx, rx) = mpsc::channel();
        let pool = Pool::new();
        let until = Instant::now() + Duration::from_secs(1);
        while Instant::now() < until {
            // SAFETY: the stream owns the event.
            unsafe { WaitForSingleObject(stream.wake.0, WAIT_MS) };
            drain(&stream.capture, &tx, &pool).unwrap();
        }
        drop(tx);
        let left: Vec<f32> = rx
            .into_iter()
            .filter_map(|message| match message {
                Msg::Frames { data, .. } => Some(data),
                _ => None,
            })
            .flat_map(|data| {
                data.chunks(usize::from(CHANNELS))
                    .map(|frame| frame[0])
                    .collect::<Vec<_>>()
            })
            .collect();
        if left.is_empty() {
            return 0.0;
        }
        let (mut sine, mut cosine) = (0.0, 0.0);
        for (at, sample) in left.iter().enumerate() {
            let phase = TAU * TONE * at as f64 / f64::from(RATE);
            sine += f64::from(*sample) * phase.sin();
            cosine += f64::from(*sample) * phase.cos();
        }
        2.0 * sine.hypot(cosine) / left.len() as f64
    }

    /// Needs an output, which a build server does not have.
    #[test]
    #[ignore = "plays a very quiet tone on the default output"]
    fn the_sound_of_the_computer_leaves_out_our_own() {
        let device = cpal::default_host().default_output_device().unwrap();
        let config = device.default_output_config().unwrap().config();
        let (channels, rate) = (usize::from(config.channels), f64::from(config.sample_rate));
        let mut at = 0_u64;
        let playing = device
            .build_output_stream(
                config,
                move |data: &mut [f32], _| {
                    for frame in data.chunks_mut(channels) {
                        frame.fill(VOLUME * (TAU * TONE * at as f64 / rate).sin() as f32);
                        at += 1;
                    }
                },
                |error| panic!("{error}"),
                None,
            )
            .unwrap();
        playing.play().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        // cpal set this thread's COM mode, and the recording needs its own, as in the app.
        let (ours, others) = std::thread::spawn(|| {
            let _com = Com::new().unwrap();
            let ours = tone_in(Scope::Program(std::process::id()));
            (ours, tone_in(Scope::Computer))
        })
        .join()
        .unwrap();
        println!("own sound {ours:.6}, everything else {others:.6}");
        assert!(ours > f64::from(VOLUME) / 4.0, "the tone plays: {ours}");
        assert!(
            others < ours / 10.0,
            "{others} of {ours} is in the recording"
        );
    }
}
