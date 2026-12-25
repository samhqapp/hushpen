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
use std::collections::{BTreeMap, HashSet};
use std::ffi::c_void;
use std::ptr::NonNull;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
}

/// Safari records and plays through WebKit XPC helpers whose windows belong to Safari.
const WEBKIT_GPU: &str = "com.apple.WebKit.GPU";
const WEBKIT_CONTENT: &str = "com.apple.WebKit.WebContent";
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

/// One Core Audio process object read from the HAL.
struct ObservedProcess {
    pid: i32,
    app: Option<String>,
    bundle_id: Option<String>,
    input: bool,
    output: bool,
}

/// Maps Safari's WebKit XPC helpers to Safari so recording and playback merge under one app and
/// window titles are read from Safari.
fn canonical_bundle_id(id: &str) -> &str {
    if id.eq_ignore_ascii_case(WEBKIT_GPU) || id.eq_ignore_ascii_case(WEBKIT_CONTENT) {
        SAFARI
    } else {
        id
    }
}

fn is_own_process(
    pid: i32,
    own_pid: i32,
    app: Option<&str>,
    own_app: Option<&str>,
    bundle_id: Option<&str>,
) -> bool {
    pid == own_pid
        || (app.is_some() && app == own_app)
        || bundle_id.is_some_and(|id| {
            let lower = id.to_ascii_lowercase();
            lower == "io.github.surajmandalcell.hushpen"
                || lower.starts_with("io.github.surajmandalcell.hushpen.")
                || lower == "app.hushpen"
                || lower.starts_with("app.hushpen.")
                || lower == "com.samhq.hushpen"
                || lower.starts_with("com.samhq.hushpen.")
        })
}

/// Turns observed Core Audio processes into the `Program` list, leaving this app out.
fn collect_programs(
    observed: &[ObservedProcess],
    own_pid: i32,
    own_app: Option<&str>,
    mut fetch_titles: impl FnMut(&str) -> Vec<String>,
) -> Vec<Program> {
    let mut recording: BTreeMap<String, String> = BTreeMap::new();
    let mut playing: HashSet<String> = HashSet::new();
    for proc in observed {
        if !proc.input && !proc.output {
            continue;
        }
        if is_own_process(
            proc.pid,
            own_pid,
            proc.app.as_deref(),
            own_app,
            proc.bundle_id.as_deref(),
        ) {
            continue;
        }
        let Some(raw_id) = proc.bundle_id.as_deref() else {
            continue;
        };
        let canonical = canonical_bundle_id(raw_id);
        let key = canonical.to_ascii_lowercase();
        if proc.input {
            recording.entry(key.clone()).or_insert_with(|| canonical.to_owned());
        }
        if proc.output {
            playing.insert(key);
        }
    }
    recording
        .into_iter()
        .map(|(key, name)| Program {
            titles: if needs_titles(&name) {
                fetch_titles(&name)
            } else {
                Vec::new()
            },
            playing: playing.contains(&key),
            // The recording takes the whole output, so no process is named.
            process: 0,
            name,
        })
        .collect()
}

/// One entry for each app that records, without this one.
fn programs() -> Vec<Program> {
    let own_pid = i32::try_from(std::process::id()).unwrap_or(0);
    let own_app = app_bundle(own_pid);
    let mut observed = Vec::new();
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
        // A helper counts as the app it is part of.
        let id = app
            .as_deref()
            .and_then(bundle_id)
            .or_else(|| text(object, kAudioProcessPropertyBundleID));
        observed.push(ObservedProcess {
            pid,
            app,
            bundle_id: id,
            input,
            output,
        });
    }
    collect_programs(&observed, own_pid, own_app.as_deref(), titles)
}

/// The outermost `.app` folder that holds the program of a process.
fn app_bundle_in_path(path: &str) -> Option<&str> {
    let end = path.find(".app/")? + ".app".len();
    Some(&path[..end])
}

/// The outermost `.app` folder that holds the program of a process.
fn app_bundle(pid: i32) -> Option<String> {
    let mut buffer = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is live and its size is given.
    let length =
        unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    let path = std::str::from_utf8(buffer.get(..usize::try_from(length).ok()?)?).ok()?;
    app_bundle_in_path(path).map(str::to_owned)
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

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_core::meeting::{App, app_of};

    #[test]
    fn app_bundle_finds_outermost_app_for_nested_helpers() {
        assert_eq!(
            app_bundle_in_path(
                "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/132/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper"
            ),
            Some("/Applications/Google Chrome.app")
        );
        assert_eq!(
            app_bundle_in_path("/Applications/zoom.us.app/Contents/MacOS/zoom.us"),
            Some("/Applications/zoom.us.app")
        );
        assert_eq!(
            app_bundle_in_path(
                "/System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU"
            ),
            None
        );
        assert_eq!(app_bundle_in_path("/usr/local/bin/hushpen"), None);
    }

    #[test]
    fn safari_webkit_input_merges_with_safari_output_and_reads_safari_titles() {
        let observed = vec![
            ObservedProcess {
                pid: 101,
                app: None,
                bundle_id: Some(WEBKIT_GPU.to_owned()),
                input: true,
                output: false,
            },
            ObservedProcess {
                pid: 102,
                app: Some("/Applications/Safari.app".to_owned()),
                bundle_id: Some(SAFARI.to_owned()),
                input: false,
                output: true,
            },
        ];
        let mut asked_titles_for = Vec::new();
        let found = collect_programs(&observed, 999, None, |id| {
            asked_titles_for.push(id.to_owned());
            vec!["Meet - abc-defg-hij".to_owned()]
        });
        assert_eq!(asked_titles_for, [SAFARI]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, SAFARI);
        assert!(found[0].playing, "WebKit input and Safari output merge");
        assert_eq!(app_of(&found[0]), Some(App::Meet));
    }

    #[test]
    fn own_process_and_own_bundle_are_excluded_and_playing_is_case_insensitive() {
        let observed = vec![
            ObservedProcess {
                pid: 500,
                app: Some("/Applications/Hushpen.app".to_owned()),
                bundle_id: Some("io.github.surajmandalcell.hushpen".to_owned()),
                input: true,
                output: true,
            },
            ObservedProcess {
                pid: 501,
                app: None,
                bundle_id: Some("io.github.surajmandalcell.hushpen.helper".to_owned()),
                input: true,
                output: false,
            },
            ObservedProcess {
                pid: 600,
                app: Some("/Applications/zoom.us.app".to_owned()),
                bundle_id: Some("us.zoom.xos".to_owned()),
                input: true,
                output: false,
            },
            ObservedProcess {
                pid: 601,
                app: Some("/Applications/zoom.us.app".to_owned()),
                bundle_id: Some("US.ZOOM.XOS".to_owned()),
                input: false,
                output: true,
            },
        ];
        let found = collect_programs(
            &observed,
            500,
            Some("/Applications/Hushpen.app"),
            |_| panic!("Zoom should not fetch window titles"),
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "us.zoom.xos");
        assert!(found[0].playing);
        assert_eq!(app_of(&found[0]), Some(App::Zoom));
    }

    /// Runs on any macOS host: reading Core Audio process objects works and leaves this app out.
    #[test]
    fn a_look_works_on_macos_and_leaves_this_app_out() {
        let mut probe = MacProbe;
        for _ in 0..2 {
            let seen = probe.snapshot();
            assert!(!seen.in_call);
            assert!(seen.using_mic.iter().all(|program| {
                let lower = program.name.to_ascii_lowercase();
                lower != "app.hushpen" && !lower.starts_with("app.hushpen.")
            }));
        }
    }
}
