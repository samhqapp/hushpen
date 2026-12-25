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
    AudioHardwareDestroyAggregateDevice, AudioHardwareDestroyProcessTap, AudioObjectID,
    CATapDescription, CATapMuteBehavior, kAudioAggregateDeviceIsPrivateKey,
    kAudioAggregateDeviceNameKey, kAudioAggregateDeviceTapAutoStartKey,
    kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey, kAudioSubTapDriftCompensationKey,
    kAudioSubTapUIDKey,
};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_foundation::{NSArray, NSOperatingSystemVersion, NSProcessInfo, NSString};
use std::ffi::CStr;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_millis(100);
/// A new device takes a moment to show up.
const DEVICE_TRIES: u32 = 20;

fn failed(error: impl std::fmt::Display) -> CaptureError {
    CaptureError::unavailable(format!("the computer's sound: {error}"))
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
        // SAFETY: an empty list of processes to leave out, so the tap hears all of them.
        let description = unsafe {
            CATapDescription::initStereoGlobalTapButExcludeProcesses(
                CATapDescription::alloc(),
                &NSArray::new(),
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

/// Records until `stop`. It takes everything the computer plays, whatever the program.
pub(super) fn record(
    _program: Option<u32>,
    tx: &Sender<Msg>,
    stop: &AtomicBool,
    opened: &Sender<Result<Scope, CaptureError>>,
) -> Result<(), CaptureError> {
    let needed = NSOperatingSystemVersion {
        majorVersion: 14,
        minorVersion: 6,
        patchVersion: 0,
    };
    if !NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(needed) {
        return Err(failed("this needs macOS 14.6"));
    }
    // The stream is declared after the tap, so it closes first.
    let (_tap, uid) = autoreleasepool(|_| Tap::new())?;
    let host = crate::host::default_host();
    let id = DeviceId::new(HostId::CoreAudio, &uid);
    let mut tries = 0;
    let (device, config) = loop {
        let found = host.device_by_id(&id);
        if let Some(device) = found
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
    let stream = device
        .build_input_stream(
            config.config(),
            move |data: &[f32], _| {
                let _ = tx.send(Msg::Frames {
                    source: Source::Mic,
                    rate,
                    channels,
                    data: data.to_vec(),
                    at: Instant::now(),
                });
            },
            move |error| {
                if !crate::host::stream_goes_on(&error) {
                    log::warn!("the computer's sound: {error}");
                    broke.store(true, Ordering::SeqCst);
                }
            },
            None,
        )
        .map_err(failed)?;
    stream.play().map_err(failed)?;
    let _ = opened.send(Ok(Scope::Computer));
    while !stop.load(Ordering::SeqCst) {
        if lost.load(Ordering::SeqCst) {
            return Err(failed("the recording of it broke off"));
        }
        std::thread::sleep(WAIT);
    }
    Ok(())
}
