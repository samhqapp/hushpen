//! A Core Audio process tap of everything the computer plays, read through a private aggregate
//! device. macOS asks the user once to allow it (`NSAudioCaptureUsageDescription`); a user who
//! says no gets silence, not an error.
#![allow(unsafe_code)]

use super::Scope;
use crate::capture::{Msg, Source};
use crate::error::CaptureError;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, HostId};
use objc2::AnyThread;
use objc2::rc::autoreleasepool;
use objc2_core_audio::{
    AudioHardwareCreateAggregateDevice, AudioHardwareCreateProcessTap,
    AudioHardwareDestroyAggregateDevice, AudioHardwareDestroyProcessTap,
    AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress, CATapDescription,
    CATapMuteBehavior, kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceNameKey,
    kAudioAggregateDeviceTapAutoStartKey, kAudioAggregateDeviceTapListKey,
    kAudioAggregateDeviceUIDKey, kAudioHardwarePropertyTranslatePIDToProcessObject,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    kAudioObjectUnknown, kAudioSubTapDriftCompensationKey, kAudioSubTapUIDKey,
};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_foundation::{NSArray, NSNumber, NSOperatingSystemVersion, NSProcessInfo, NSString};
use std::ffi::{CStr, c_void};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_millis(100);
/// How often the tap device is checked for format or output changes (such as switching headsets).
const POLL: Duration = Duration::from_secs(1);
/// A new device takes a moment to show up.
const DEVICE_TRIES: u32 = 20;

/// Process taps require macOS 14.6 or later.
pub(super) fn supported() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 14,
        minorVersion: 6,
        patchVersion: 0,
    })
}

fn failed(error: impl std::fmt::Display) -> CaptureError {
    CaptureError::unavailable(format!("the computer's sound: {error}"))
}

/// Core Audio's process object for this app, if the HAL already tracks one. Excluding it keeps
/// Hushpen's own cue sounds and Read Aloud out of the other side's recording.
fn own_process_object() -> Option<AudioObjectID> {
    let pid = i32::try_from(std::process::id()).ok()?;
    let address = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyTranslatePIDToProcessObject,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut object: AudioObjectID = kAudioObjectUnknown;
    let mut size = size_of::<AudioObjectID>() as u32;
    // SAFETY: `address`, `pid`, `size`, and `object` are live for the call and match the
    // documented qualifier (`pid_t`) and output (`AudioObjectID`) types.
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as AudioObjectID,
            NonNull::from(&address),
            size_of::<i32>() as u32,
            (&raw const pid).cast::<c_void>(),
            NonNull::from(&mut size),
            NonNull::from(&mut object).cast::<c_void>(),
        )
    };
    (status == 0 && object != kAudioObjectUnknown).then_some(object)
}

/// Whether a stream error warrants reopening the tap: device or format changes reopen so the new
/// sample rate is picked up, while transient underruns and priority hints keep running.
fn should_reopen_error(error: &cpal::Error) -> bool {
    matches!(error.kind(), cpal::ErrorKind::DeviceChanged) || !crate::host::stream_goes_on(error)
}

/// Whether the aggregate tap device changed its stream format.
fn format_changed(current: (u32, u16), now: (u32, u16)) -> bool {
    current != now
}

/// The tap and the device that carries it. Both go when this is dropped.
struct Tap {
    tap: AudioObjectID,
    device: Option<AudioObjectID>,
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: this value made both objects and destroys each once.
        unsafe {
            if let Some(device) = self.device {
                AudioHardwareDestroyAggregateDevice(device);
            }
            AudioHardwareDestroyProcessTap(self.tap);
        }
    }
}

fn key(name: &CStr) -> CFRetained<CFString> {
    CFString::from_str(&name.to_string_lossy())
}

impl Tap {
    /// Makes both objects and returns the id of the device for them.
    fn new() -> Result<(Self, String), CaptureError> {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let uid = format!(
            "app.hushpen.meeting-tap.{}.{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        );
        let excluded = match own_process_object() {
            Some(object) => {
                let number = NSNumber::numberWithUnsignedInt(object);
                NSArray::from_slice(&[&*number])
            }
            None => NSArray::new(),
        };
        // SAFETY: exclude only this app's own audio process object (if present), so the tap hears
        // everything else the computer plays without Hushpen's own cues.
        let description = unsafe {
            CATapDescription::initStereoGlobalTapButExcludeProcesses(
                CATapDescription::alloc(),
                &excluded,
            )
        };
        // SAFETY: setters of a live description.
        unsafe {
            description.setName(&NSString::from_str("Hushpen meeting"));
            description.setPrivate(true);
            // The user still hears the call.
            description.setMuteBehavior(CATapMuteBehavior::Unmuted);
        }
        let mut tap = 0;
        // SAFETY: the description and the out pointer are live for the call.
        let status = unsafe { AudioHardwareCreateProcessTap(Some(&description), &mut tap) };
        if status != 0 {
            return Err(failed(format!("the tap was refused ({status})")));
        }
        let mut made = Self { tap, device: None };
        // SAFETY: a getter of a live description.
        let tap_uid = CFString::from_str(&unsafe { description.UUID() }.UUIDString().to_string());

        let yes = CFBoolean::new(true);
        let entry = CFDictionary::<CFString, CFType>::from_slices(
            &[
                &*key(kAudioSubTapUIDKey),
                &*key(kAudioSubTapDriftCompensationKey),
            ],
            &[(*tap_uid).as_ref(), (*yes).as_ref()],
        );
        let entry: &CFDictionary = (*entry).as_ref();
        let taps = CFArray::from_objects(&[entry]);
        let (name, device_uid) = (
            CFString::from_str("Hushpen meeting"),
            CFString::from_str(&uid),
        );
        let properties = CFDictionary::<CFString, CFType>::from_slices(
            &[
                &*key(kAudioAggregateDeviceNameKey),
                &*key(kAudioAggregateDeviceUIDKey),
                &*key(kAudioAggregateDeviceTapListKey),
                &*key(kAudioAggregateDeviceTapAutoStartKey),
                &*key(kAudioAggregateDeviceIsPrivateKey),
            ],
            &[
                (*name).as_ref(),
                (*device_uid).as_ref(),
                (*taps).as_ref(),
                (*yes).as_ref(),
                (*yes).as_ref(),
            ],
        );
        let mut device = 0;
        // SAFETY: the dictionary holds the keys and value types of an aggregate device, and the
        // out pointer is live.
        let status = unsafe {
            AudioHardwareCreateAggregateDevice((*properties).as_ref(), NonNull::from(&mut device))
        };
        if status != 0 {
            return Err(failed(format!("its device was refused ({status})")));
        }
        made.device = Some(device);
        Ok((made, uid))
    }
}

/// A running Core Audio process tap and its CPAL input stream.
struct TapStream {
    /// Declared before `_tap` so Rust drops the stream before destroying the aggregate device and
    /// process tap.
    _stream: cpal::Stream,
    _tap: Tap,
    device_id: DeviceId,
    rate: u32,
    channels: u16,
    lost: Arc<AtomicBool>,
}

impl TapStream {
    fn open(host: &cpal::Host, tx: &Sender<Msg>, stop: &AtomicBool) -> Result<Self, CaptureError> {
        let (tap, uid) = autoreleasepool(|_| Tap::new())?;
        let device_id = DeviceId::new(HostId::CoreAudio, &uid);
        let mut tries = 0;
        let (device, config) = loop {
            if stop.load(Ordering::SeqCst) {
                return Err(failed("stopped while opening"));
            }
            if let Some(device) = host.device_by_id(&device_id)
                && let Ok(config) = device.default_input_config()
            {
                break (device, config);
            }
            tries += 1;
            if tries == DEVICE_TRIES {
                return Err(failed("its device did not show up"));
            }
            std::thread::sleep(WAIT);
        };
        let (rate, channels) = (config.sample_rate(), config.channels());
        let lost = Arc::new(AtomicBool::new(false));
        let broke = Arc::clone(&lost);
        let tx = tx.clone();
        let pool = crate::packet::Pool::new();
        let stream = device
            .build_input_stream(
                config.config(),
                move |data: &[f32], _| {
                    let mut packet = pool.take();
                    packet.samples.extend_from_slice(data);
                    let _ = tx.send(Msg::Frames {
                        source: Source::Mic,
                        rate,
                        channels,
                        data: packet,
                        at: Instant::now(),
                    });
                },
                move |error| {
                    if should_reopen_error(&error) {
                        log::info!("the computer's sound broke off and will reopen: {error}");
                        broke.store(true, Ordering::SeqCst);
                    }
                },
                None,
            )
            .map_err(failed)?;
        stream.play().map_err(failed)?;
        Ok(Self {
            _stream: stream,
            _tap: tap,
            device_id,
            rate,
            channels,
            lost,
        })
    }

    fn format_drifted(&self, host: &cpal::Host) -> bool {
        match host
            .device_by_id(&self.device_id)
            .and_then(|device| device.default_input_config().ok())
        {
            Some(config) => format_changed(
                (self.rate, self.channels),
                (config.sample_rate(), config.channels()),
            ),
            None => true,
        }
    }
}

/// Records until `stop`. It takes everything the computer plays (except this app), and reopens
/// the tap if an output switch or format change interrupts the stream.
pub(super) fn record(
    _program: Option<u32>,
    tx: &Sender<Msg>,
    stop: &AtomicBool,
    opened: &Sender<Result<Scope, CaptureError>>,
) -> Result<(), CaptureError> {
    if !supported() {
        return Err(failed("this needs macOS 14.6"));
    }
    let host = crate::host::default_host();
    let mut stream = Some(TapStream::open(&host, tx, stop)?);
    let _ = opened.send(Ok(Scope::Computer));
    let mut next_poll = Instant::now() + POLL;
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(WAIT);
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let poll_due = Instant::now() >= next_poll;
        let broken = stream
            .as_ref()
            .is_some_and(|s| s.lost.load(Ordering::SeqCst));
        let drifted = poll_due && stream.as_ref().is_some_and(|s| s.format_drifted(&host));
        if broken || drifted || (poll_due && stream.is_none()) {
            next_poll = Instant::now() + POLL;
            // Drop the old stream and tap before creating a fresh aggregate device.
            drop(stream.take());
            stream = TapStream::open(&host, tx, stop)
                .map_err(|error| log::info!("the computer's sound opens again later: {error}"))
                .ok();
        } else if poll_due {
            next_poll = Instant::now() + POLL;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::{Error, ErrorKind};

    #[test]
    fn supported_reflects_macos_14_6_requirement() {
        let info = NSProcessInfo::processInfo().operatingSystemVersion();
        let expected =
            info.majorVersion > 14 || (info.majorVersion == 14 && info.minorVersion >= 6);
        assert_eq!(supported(), expected);
    }

    #[test]
    fn own_process_object_lookup_never_returns_unknown() {
        if let Some(object) = own_process_object() {
            assert_ne!(object, kAudioObjectUnknown);
        }
    }

    #[test]
    fn device_changes_and_fatal_errors_reopen_while_benign_hiccups_continue() {
        assert!(should_reopen_error(&Error::new(ErrorKind::DeviceChanged)));
        assert!(should_reopen_error(&Error::new(
            ErrorKind::DeviceNotAvailable
        )));
        assert!(should_reopen_error(&Error::new(
            ErrorKind::StreamInvalidated
        )));
        assert!(!should_reopen_error(&Error::new(ErrorKind::Xrun)));
        assert!(!should_reopen_error(&Error::new(ErrorKind::RealtimeDenied)));
    }

    #[test]
    fn format_change_detects_rate_or_channel_shifts() {
        assert!(!format_changed((48_000, 2), (48_000, 2)));
        assert!(format_changed((48_000, 2), (24_000, 2)));
        assert!(format_changed((48_000, 2), (48_000, 1)));
    }

    #[test]
    #[ignore = "prompts for system audio capture permission on first run"]
    fn tap_drop_leaves_no_aggregate_device_behind() {
        let host = crate::host::default_host();
        let (tap, uid) = autoreleasepool(|_| Tap::new()).unwrap();
        let id = DeviceId::new(HostId::CoreAudio, &uid);
        drop(tap);
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            host.device_by_id(&id).is_none(),
            "aggregate device {uid} must not remain after drop"
        );
    }
}
