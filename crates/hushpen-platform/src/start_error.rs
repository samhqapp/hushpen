//! A start that fails has no window to say why. On Windows the app has no console either, so
//! the reason goes into a system message box.

/// The GUI subsystem has no inherited console for interactive CLI calls.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn attach_parent_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: the documented parent sentinel takes no pointers. Redirected
    // handles are already supplied by the launching tool.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// Prints the reason, and shows it when nobody can read the print.
pub fn report(reason: &str) {
    eprintln!("hushpen: {reason}");
    #[cfg(target_os = "windows")]
    imp::show(reason);
}

/// Why this processor cannot run the app, or `None` when it can.
pub fn unsupported_cpu() -> Option<&'static str> {
    #[cfg(target_os = "windows")]
    if !imp::has_avx2() {
        return Some(
            "Hushpen requires a processor with AVX2. Most processors made since 2015 have it.",
        );
    }
    None
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod imp {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::System::Threading::{
        IsProcessorFeaturePresent, PF_AVX2_INSTRUCTIONS_AVAILABLE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    use windows::core::{HSTRING, w};

    pub(super) fn show(reason: &str) {
        // A terminal, a script, or a test reads stderr. A box would only block it.
        if !std::io::stderr().as_raw_handle().is_null() {
            return;
        }
        // SAFETY: both strings are terminated and live until the box closes.
        unsafe { MessageBoxW(None, &HSTRING::from(reason), w!("Hushpen"), MB_ICONERROR) };
    }

    /// The build uses AVX2 everywhere (.cargo/config.toml), so `is_x86_feature_detected` is a
    /// constant here and only the system can tell.
    pub(super) fn has_avx2() -> bool {
        // SAFETY: a value query with no memory of ours.
        unsafe { IsProcessorFeaturePresent(PF_AVX2_INSTRUCTIONS_AVAILABLE) }.as_bool()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_test_machine_can_run_the_app() {
        assert_eq!(super::unsupported_cpu(), None);
    }
}
