//! Which programs use the microphone now, for the meeting detector of `hushpen_core::meeting`.
//!
//! Windows asks WASAPI, Linux asks PipeWire, macOS asks Core Audio.

use hushpen_core::meeting::Probe;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// The probe of this system. It belongs to one thread, which calls it again and again.
pub fn probe() -> Option<Box<dyn Probe>> {
    #[cfg(target_os = "windows")]
    return Some(Box::new(windows::WindowsProbe::default()));
    // PipeWire may start after the app, so the probe stays and looks again.
    #[cfg(target_os = "linux")]
    return Some(Box::new(linux::LinuxProbe::default()));
    #[cfg(target_os = "macos")]
    return macos::supported().then(|| Box::new(macos::MacProbe) as Box<dyn Probe>);
}

/// Whether this system can notice a meeting: on Linux it needs PipeWire and `pw-dump`, on
/// macOS version 14.6.
pub fn supported() -> bool {
    #[cfg(target_os = "windows")]
    return true;
    #[cfg(target_os = "linux")]
    {
        static SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *SUPPORTED.get_or_init(|| linux::graph().is_some())
    }
    #[cfg(target_os = "macos")]
    return macos::supported();
}

/// The running processes, to find the program a helper process belongs to.
#[cfg(any(target_os = "windows", target_os = "linux", test))]
mod tree {
    use std::collections::{HashMap, HashSet};

    /// Teams shows its call in the web view of Windows, which holds the microphone for it.
    const WEB_VIEW: &str = "msedgewebview2.exe";

    #[derive(Default)]
    pub struct Tree {
        /// Parent and file name by process id.
        pub processes: HashMap<u32, (u32, String)>,
    }

    impl Tree {
        pub fn name(&self, id: u32) -> Option<&str> {
            self.processes.get(&id).map(|(_, name)| name.as_str())
        }

        /// The process that started this one, as far up as it is still the same program.
        pub fn root(&self, id: u32) -> u32 {
            let mut at = id;
            // Windows gives a dead parent's id to a new process, so parents can form a ring.
            let mut seen = HashSet::from([id]);
            while let Some((parent, name)) = self.processes.get(&at) {
                let Some(above) = self.name(*parent) else {
                    break;
                };
                let same = above.eq_ignore_ascii_case(name) || name.eq_ignore_ascii_case(WEB_VIEW);
                if !same || !seen.insert(*parent) {
                    break;
                }
                at = *parent;
            }
            at
        }

        /// Whether `id` is `ancestor` or was started by it, directly or not.
        pub fn is_under(&self, id: u32, ancestor: u32) -> bool {
            let mut at = id;
            let mut seen = HashSet::new();
            while at != ancestor {
                if !seen.insert(at) {
                    return false;
                }
                let Some((parent, _)) = self.processes.get(&at) else {
                    return false;
                };
                at = *parent;
            }
            true
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn tree(processes: &[(u32, u32, &str)]) -> Tree {
            Tree {
                processes: processes
                    .iter()
                    .map(|(id, parent, name)| (*id, (*parent, (*name).to_owned())))
                    .collect(),
            }
        }

        #[test]
        fn a_helper_belongs_to_the_program_that_started_it() {
            let tree = tree(&[
                (1, 0, "explorer.exe"),
                (10, 1, "chrome.exe"),
                (11, 10, "Chrome.exe"),
                (12, 11, "chrome.exe"),
                (20, 1, "ms-teams.exe"),
                (21, 20, "msedgewebview2.exe"),
                (22, 21, "msedgewebview2.exe"),
                (30, 10, "Zoom.exe"),
            ]);
            assert_eq!(tree.root(12), 10);
            assert_eq!(tree.root(10), 10, "not the desktop that opened it");
            assert_eq!(tree.root(22), 20, "the web view is Teams");
            assert_eq!(tree.root(30), 30, "a link in the browser opened Zoom");
            assert_eq!(tree.root(99), 99, "a process that is gone");
        }

        #[test]
        fn a_ring_of_reused_ids_ends() {
            let tree = tree(&[(1, 2, "a.exe"), (2, 1, "a.exe"), (3, 3, "a.exe")]);
            assert_eq!(tree.root(1), 2);
            assert_eq!(tree.root(3), 3);
            assert!(!tree.is_under(1, 9) && !tree.is_under(3, 9));
        }

        #[test]
        fn own_workers_are_under_the_app() {
            let tree = tree(&[
                (5, 1, "hushpen.exe"),
                (6, 5, "hushpen-asr.exe"),
                (7, 1, "x"),
            ]);
            assert!(tree.is_under(5, 5) && tree.is_under(6, 5));
            assert!(!tree.is_under(7, 5));
        }
    }
}
