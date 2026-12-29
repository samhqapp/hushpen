//! Lets [`hushpen_core::pace`] hold back the native speech models before each step of their work.

extern "C" fn wait() {
    hushpen_core::pace::wait();
}

/// Turns the CPU limit of an iPhone app in the background on or off.
pub(crate) fn set(on: bool) {
    // SAFETY: the hook is a plain function that lives as long as the program.
    unsafe { whisper_rs_sys::hushpen_set_pace(Some(wait)) };
    hushpen_core::pace::set(on);
}
