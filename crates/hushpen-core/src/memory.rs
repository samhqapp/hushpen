//! The 10% free memory rule for model loads (D-59), and the two system readings it needs.
//! The readings are the only IO in this crate: they are small, read-only, and shared by the
//! engine supervisor, the host, and the app.

use std::path::Path;

#[path = "reclaim.rs"]
mod reclaim;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub use reclaim::prepare_speech_heap;
pub use reclaim::release_unused;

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

    /// RAM plus the GPU memory the process holds, like the macOS footprint. A model on the
    /// GPU keeps its weights out of VmRSS: 191 MB RSS where the GPU held 1.26 GB.
    pub fn resident(pid: u32) -> Option<u64> {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let fdinfo = std::fs::read_dir(format!("/proc/{pid}/fdinfo"))
            .into_iter()
            .flatten()
            .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok());
        Some(super::kib_field(&status, "VmRSS:")? + super::gpu_bytes(fdinfo))
    }
}

/// The VRAM and GTT bytes in DRM fdinfo texts, each GPU client counted once. Drivers without
/// DRM fdinfo (NVIDIA's own driver) add nothing.
#[cfg(any(target_os = "linux", test))]
fn gpu_bytes(fdinfo: impl Iterator<Item = String>) -> u64 {
    let mut seen = std::collections::HashSet::new();
    fdinfo
        .filter(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("drm-client-id:"))
                .is_some_and(|id| seen.insert(id.trim().to_owned()))
        })
        .map(|text| {
            ["drm-memory-vram:", "drm-memory-gtt:"]
                .iter()
                .filter_map(|field| {
                    let line = text.lines().find_map(|line| line.strip_prefix(field))?;
                    let kib = line
                        .trim()
                        .strip_suffix("KiB")?
                        .trim()
                        .parse::<u64>()
                        .ok()?;
                    kib.checked_mul(1024)
                })
                .sum::<u64>()
        })
        .sum()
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

    /// The physical footprint, the number Activity Monitor shows. The resident size misses the
    /// model weights in Metal buffers: 20 MB where the footprint was 562 MB.
    pub fn resident(pid: u32) -> Option<u64> {
        // SAFETY: the buffer is a zeroed `rusage_info_v2`, the struct the V2 flavor fills.
        unsafe {
            let mut info: libc::rusage_info_v2 = zeroed();
            let read = libc::proc_pid_rusage(
                libc::c_int::try_from(pid).ok()?,
                libc::RUSAGE_INFO_V2,
                (&raw mut info).cast(),
            );
            (read == 0).then_some(info.ri_phys_footprint)
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod platform {
    #[cfg(windows)]
    #[allow(unsafe_code)]
    pub fn system() -> Option<(u64, u64)> {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: the buffer is writable and names its own size.
        unsafe { GlobalMemoryStatusEx(&raw mut status) }.ok()?;
        Some((status.ullTotalPhys, status.ullAvailPhys))
    }

    #[cfg(not(windows))]
    pub fn system() -> Option<(u64, u64)> {
        None
    }

    #[cfg(windows)]
    #[allow(unsafe_code)]
    pub fn resident(pid: u32) -> Option<u64> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: size,
            ..Default::default()
        };
        // SAFETY: the buffer matches the supplied size. Close our handle even if the query fails.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let read = K32GetProcessMemoryInfo(process, &raw mut counters, size);
            let _ = CloseHandle(process);
            read.as_bool().then_some(counters.WorkingSetSize as u64)
        }
    }

    #[cfg(not(windows))]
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

    #[test]
    fn gpu_memory_counts_vram_and_gtt_once_per_client() {
        let fd = |id: u32| {
            format!(
                "pos:\t0\ndrm-driver:\tamdgpu\ndrm-client-id:\t{id}\ndrm-memory-cpu: \t0 KiB\n\
                 drm-memory-gtt: \t19356 KiB\ndrm-memory-vram:\t1263024 KiB\n"
            )
        };
        let one = (1263024 + 19356) * 1024;
        assert_eq!(gpu_bytes([fd(359)].into_iter()), one);
        // Two fds of one client are one allocation; another client adds its own.
        assert_eq!(gpu_bytes([fd(359), fd(359), fd(360)].into_iter()), 2 * one);
        // A plain file or pipe has no DRM fields.
        assert_eq!(
            gpu_bytes(["pos:\t0\nflags:\t02\n".to_owned()].into_iter()),
            0
        );
    }

    #[test]
    fn this_system_and_this_process_have_readings() {
        let (total, available) = system().unwrap();
        assert!(total > 0 && available <= total);
        assert!(resident(std::process::id()).unwrap() > 0);
    }

    #[test]
    fn the_reading_counts_memory_the_process_wrote() {
        let before = resident(std::process::id()).unwrap();
        let held = vec![1u8; 64 << 20];
        let after = resident(std::process::id()).unwrap();
        assert!(after >= before + (48 << 20), "{before} -> {after}");
        drop(held);
    }
}
