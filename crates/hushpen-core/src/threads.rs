//! How many threads the speech engine uses.

use serde_json::Value;

const AUTO_MIN: usize = 2;
const AUTO_MAX: usize = 8;

/// `auto`: leave one CPU to the app, never fewer than 2 or more than 8 threads.
pub fn auto_threads(cpus: usize) -> usize {
    cpus.saturating_sub(1).clamp(AUTO_MIN, AUTO_MAX)
}

/// Reads the `engine.threads` setting: the text `auto` or a whole number. Anything else counts
/// as `auto`, because the settings store already refuses bad values.
pub fn resolve_threads(setting: Option<&Value>, cpus: usize) -> usize {
    match setting.and_then(Value::as_u64) {
        Some(count) if count >= 1 => usize::try_from(count).unwrap_or(AUTO_MAX),
        _ => auto_threads(cpus),
    }
}

/// On Windows, runs this process one step ahead of normal programs, or beside them again. The
/// threads of a speech model spin while they wait for each other, so one thread that gets no
/// core stalls them all: beside an AI cleanup on 4 cores, 5 s of speech took 15 s, not 1.9 s.
#[cfg_attr(windows, allow(unsafe_code))]
pub fn run_ahead(ahead: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, NORMAL_PRIORITY_CLASS, SetPriorityClass,
        };
        let class = if ahead {
            ABOVE_NORMAL_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        // SAFETY: the handle of this process is always valid. A refusal leaves the old priority.
        let _ = unsafe { SetPriorityClass(GetCurrentProcess(), class) };
    }
    #[cfg(not(windows))]
    let _ = ahead;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(windows)]
    #[test]
    #[allow(unsafe_code)]
    fn the_process_runs_ahead_and_beside_again() {
        use windows::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass, NORMAL_PRIORITY_CLASS,
        };
        // SAFETY: a query of this process.
        let class = || unsafe { GetPriorityClass(GetCurrentProcess()) };
        run_ahead(true);
        assert_eq!(class(), ABOVE_NORMAL_PRIORITY_CLASS.0);
        run_ahead(false);
        assert_eq!(class(), NORMAL_PRIORITY_CLASS.0);
    }

    #[test]
    fn auto_keeps_one_cpu_free_within_2_and_8() {
        assert_eq!(auto_threads(1), 2);
        assert_eq!(auto_threads(2), 2);
        assert_eq!(auto_threads(4), 3);
        assert_eq!(auto_threads(9), 8);
        assert_eq!(auto_threads(64), 8);
    }

    #[test]
    fn a_number_wins_over_auto() {
        assert_eq!(resolve_threads(Some(&json!(3)), 2), 3);
        assert_eq!(resolve_threads(Some(&json!("auto")), 2), 2);
        assert_eq!(resolve_threads(None, 6), 5);
        assert_eq!(resolve_threads(Some(&json!(0)), 6), 5);
    }
}
