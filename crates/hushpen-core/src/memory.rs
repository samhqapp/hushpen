//! The 10% free memory rule for model loads (D-59), and the two system readings it needs.
//! The readings are the only IO in this crate: they are small, read-only, and shared by the
//! engine supervisor, the host, and the app.

use std::path::Path;

/// A load may go ahead when free memory after it stays at least 10% of system RAM.
pub fn room_after_load(total: u64, available: u64, need: u64) -> bool {
    available.saturating_sub(need) >= total / 10
}

/// Load before you speak and a user's Load skip the memory check.
pub fn may_load(force: bool, total: u64, available: u64, need: u64) -> bool {
    force || room_after_load(total, available, need)
}

/// Why a load waits, in plain words: `0.6 GB free, it needs 1.1 GB and 1.6 GB stays for the system`.
pub fn refusal(total: u64, available: u64, need: u64) -> String {
    format!(
        "{} GB free, it needs {} GB and {} GB stays for the system",
        gb(available),
        gb(need),
        gb(total / 10)
    )
}

fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1e9)
}

/// The memory a model needs once loaded: the catalog's `ram_idle_bytes` for a speech or
/// cleanup file of that name, else the file's length, else 0.
pub fn need_for(path: &Path) -> u64 {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let catalog = crate::catalog::embedded();
    catalog
        .whisper
        .iter()
        .chain(&catalog.llm)
        .find(|entry| entry.files.iter().any(|file| file.file == name))
        .and_then(|entry| entry.info.as_ref())
        .map(|info| info.ram_idle_bytes)
        .unwrap_or_else(|| std::fs::metadata(path).map_or(0, |meta| meta.len()))
}

/// System RAM and the memory free for a new load, in bytes. `None` on systems without a reading.
pub fn system() -> Option<(u64, u64)> {
    platform::system()
}

/// The bytes a process holds in RAM. `None` when the process is gone or there is no reading.
pub fn resident(pid: u32) -> Option<u64> {
    platform::resident(pid)
}

#[cfg(any(target_os = "linux", test))]
fn kib_field(text: &str, field: &str) -> Option<u64> {
    let mut fields = text
        .lines()
        .find_map(|line| line.strip_prefix(field))?
        .split_whitespace();
    let value = fields.next()?.parse::<u64>().ok()?.checked_mul(1024)?;
    (fields.next() == Some("kB")).then_some(value)
}

#[cfg(target_os = "linux")]
mod platform {
    pub fn system() -> Option<(u64, u64)> {
        let info = std::fs::read_to_string("/proc/meminfo").ok()?;
        Some((
            super::kib_field(&info, "MemTotal:")?,
            super::kib_field(&info, "MemAvailable:")?,
        ))
    }

    pub fn resident(pid: u32) -> Option<u64> {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        super::kib_field(&status, "VmRSS:")
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod platform {
    use std::mem::{size_of, zeroed};

    pub fn system() -> Option<(u64, u64)> {
        let mut total: u64 = 0;
        let mut size = size_of::<u64>();
        // SAFETY: `hw.memsize` is a u64, and `size` holds the buffer length.
        let found = unsafe {
            libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                (&raw mut total).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        if found != 0 {
            return None;
        }
        // SAFETY: plain C structs and counts, filled by the kernel.
        let (pages, page) = unsafe {
            let mut stats: libc::vm_statistics64 = zeroed();
            let mut count = libc::HOST_VM_INFO64_COUNT;
            #[allow(deprecated)]
            let host = libc::mach_host_self();
            if libc::host_statistics64(
                host,
                libc::HOST_VM_INFO64,
                (&raw mut stats).cast(),
                &mut count,
            ) != libc::KERN_SUCCESS
            {
                return None;
            }
            let pages = u64::from(stats.free_count)
                + u64::from(stats.inactive_count)
                + u64::from(stats.purgeable_count)
                + u64::from(stats.speculative_count);
            (
                pages,
                u64::try_from(libc::sysconf(libc::_SC_PAGESIZE)).ok()?,
            )
        };
        Some((total, pages.saturating_mul(page)))
    }

    pub fn resident(pid: u32) -> Option<u64> {
        // SAFETY: the buffer is a zeroed `proc_taskinfo` and its exact size is passed.
        unsafe {
            let mut info: libc::proc_taskinfo = zeroed();
            let size = size_of::<libc::proc_taskinfo>() as libc::c_int;
            let read = libc::proc_pidinfo(
                libc::c_int::try_from(pid).ok()?,
                libc::PROC_PIDTASKINFO,
                0,
                (&raw mut info).cast(),
                size,
            );
            (read == size).then_some(info.pti_resident_size)
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod platform {
    pub fn system() -> Option<(u64, u64)> {
        None
    }

    pub fn resident(_pid: u32) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    #[test]
    fn a_load_needs_ten_percent_of_ram_left_after_it() {
        assert!(room_after_load(16 * GB, 4 * GB, GB));
        assert!(!room_after_load(16 * GB, 2 * GB, GB));
        assert!(room_after_load(10 * GB, 2 * GB, GB));
        assert!(!room_after_load(10 * GB, 2 * GB - 1, GB));
        assert!(!room_after_load(10 * GB, GB / 2, GB));
    }

    #[test]
    fn keep_loaded_overrides_a_refusal() {
        assert!(!may_load(false, 16 * GB, GB, GB));
        assert!(may_load(true, 16 * GB, GB, GB));
        assert!(may_load(false, 16 * GB, 4 * GB, GB));
    }

    #[test]
    fn the_refusal_names_free_need_and_reserve() {
        assert_eq!(
            refusal(16 * GB, 600_000_000, 1_100_000_000),
            "0.6 GB free, it needs 1.1 GB and 1.6 GB stays for the system"
        );
    }

    #[test]
    fn catalog_files_need_their_idle_memory_and_readings_parse_kib() {
        let entry = &crate::catalog::embedded().whisper[0];
        let need = need_for(Path::new(&entry.files[0].file));
        assert_eq!(need, entry.info.as_ref().unwrap().ram_idle_bytes);
        assert_eq!(need_for(Path::new("/missing/unknown.bin")), 0);
        assert_eq!(
            kib_field("MemTotal: 8 kB\nVmRSS:\t  4 kB\n", "VmRSS:"),
            Some(4096)
        );
        assert_eq!(kib_field("VmRSS: 4 MB", "VmRSS:"), None);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn this_system_and_this_process_have_readings() {
        let (total, available) = system().unwrap();
        assert!(total > 0 && available <= total);
        assert!(resident(std::process::id()).unwrap() > 0);
    }
}
