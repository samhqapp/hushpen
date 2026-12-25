//! The Core Audio process objects with running input, and the apps behind them. Titles of
//! browser windows come from the accessibility API, which the app already asks for to type text.
#![allow(unsafe_code)]

use crate::insert::macos::guard::{attribute, with_timeout};
use core_foundation::array::CFArray;
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::string::CFString;
use hushpen_core::meeting::{Probe, Program, Snapshot, needs_titles};
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::NSRunningApplication;
use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, kAudioHardwarePropertyProcessObjectList,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    kAudioProcessPropertyBundleID, kAudioProcessPropertyIsRunningInput,
    kAudioProcessPropertyIsRunningOutput, kAudioProcessPropertyPID,
};
use objc2_foundation::{NSBundle, NSOperatingSystemVersion, NSProcessInfo, NSString};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::NonNull;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
}

/// Safari records through this WebKit process, and its windows belong to Safari.
const WEBKIT: &str = "com.apple.WebKit.GPU";
const SAFARI: &str = "com.apple.Safari";

/// The recording of the other side needs a process tap, which works from macOS 14.6.
pub fn supported() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 14,
        minorVersion: 6,
        patchVersion: 0,
    })
}

pub struct MacProbe;

impl Probe for MacProbe {
    fn snapshot(&mut self) -> Snapshot {
        autoreleasepool(|_| Snapshot {
            using_mic: programs(),
            in_call: false,
        })
    }
}

/// One entry for each app that records, without this one.
fn programs() -> Vec<Program> {
    let own_pid = i32::try_from(std::process::id()).unwrap_or(0);
    let own_app = app_bundle(own_pid);
    let mut recording = BTreeMap::new();
    let mut playing = Vec::new();
    for object in process_objects() {
        let flag = |selector| number::<u32>(object, selector) == Some(1);
        let input = flag(kAudioProcessPropertyIsRunningInput);
        let output = flag(kAudioProcessPropertyIsRunningOutput);
        if !input && !output {
            continue;
        }
        let Some(pid) = number::<i32>(object, kAudioProcessPropertyPID) else {
            continue;
        };
        let app = app_bundle(pid);
        if pid == own_pid || (app.is_some() && app == own_app) {
            continue;
        }
        // A helper counts as the app it is part of.
        let id = app
            .and_then(|path| bundle_id(&path))
            .or_else(|| text(object, kAudioProcessPropertyBundleID));
        let Some(id) = id else { continue };
        if input {
            recording.insert(id.clone(), ());
        }
        if output {
            playing.push(id);
        }
    }
    recording
        .into_keys()
        .map(|name| Program {
            titles: if needs_titles(&name) {
                titles(if name == WEBKIT { SAFARI } else { &name })
            } else {
                Vec::new()
            },
            playing: playing.contains(&name),
            // The recording takes the whole output, so no process is named.
            process: 0,
            name,
        })
        .collect()
}

/// The outermost `.app` folder that holds the program of a process.
fn app_bundle(pid: i32) -> Option<String> {
    let mut buffer = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is live and its size is given.
    let length =
        unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    let path = std::str::from_utf8(buffer.get(..usize::try_from(length).ok()?)?).ok()?;
    let end = path.find(".app/")? + ".app".len();
    Some(path[..end].to_owned())
}

fn bundle_id(path: &str) -> Option<String> {
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(path))?;
    Some(bundle.bundleIdentifier()?.to_string())
}

fn address(selector: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// Empty on a system without process objects.
fn process_objects() -> Vec<AudioObjectID> {
    let system = kAudioObjectSystemObject as AudioObjectID;
    let address = address(kAudioHardwarePropertyProcessObjectList);
    let mut size = 0_u32;
    // SAFETY: the address and the size are live for the call.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            system,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    let mut objects = vec![0_u32; size as usize / size_of::<AudioObjectID>()];
    let Some(out) = NonNull::new(objects.as_mut_ptr()) else {
        return Vec::new();
    };
    // SAFETY: `objects` holds `size` bytes, and Core Audio writes no more than it is told.
    let status = unsafe {
        AudioObjectGetPropertyData(
            system,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            out.cast::<c_void>(),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    objects.truncate(size as usize / size_of::<AudioObjectID>());
    objects
}

/// A property that is one plain value.
fn number<T: Copy + Default>(object: AudioObjectID, selector: u32) -> Option<T> {
    let address = address(selector);
    let mut value = T::default();
    let mut size = size_of::<T>() as u32;
    // SAFETY: `value` holds `size` bytes, and `T` is a plain number.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

/// A property that is a string, which the caller then owns.
fn text(object: AudioObjectID, selector: u32) -> Option<String> {
    let address = address(selector);
    let mut value: *const c_void = std::ptr::null();
    let mut size = size_of::<*const c_void>() as u32;
    // SAFETY: Core Audio writes one string reference into `value`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    if status != 0 || value.is_null() {
        return None;
    }
    // SAFETY: the string is returned with a reference that this wrapper now owns.
    let value = unsafe { CFString::wrap_under_create_rule(value.cast()) };
    Some(value.to_string()).filter(|value| !value.is_empty())
}

/// The window titles of an app, or none without the accessibility permission.
fn titles(id: &str) -> Vec<String> {
    let running: Retained<_> =
        NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(id));
    let mut titles = Vec::new();
    for app in running.iter() {
        // SAFETY: "Create" returns a +1 reference that this wrapper now owns.
        let element = unsafe {
            let raw = AXUIElementCreateApplication(app.processIdentifier());
            if raw.is_null() {
                continue;
            }
            CFType::wrap_under_create_rule(raw)
        };
        with_timeout(&element, 0.25);
        let Some(windows) = attribute(&element, "AXWindows") else {
            continue;
        };
        if !windows.instance_of::<CFArray>() {
            continue;
        }
        // SAFETY: the value is an array, and the wrapper takes its own reference.
        let windows: CFArray<CFType> =
            unsafe { TCFType::wrap_under_get_rule(windows.as_CFTypeRef().cast()) };
        for window in windows.iter() {
            let title = attribute(&window, "AXTitle")
                .and_then(|title| title.downcast_into::<CFString>())
                .map(|title| title.to_string());
            titles.extend(title);
        }
    }
    titles
}
