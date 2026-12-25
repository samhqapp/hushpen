//! `madvise(MADV_PAGEOUT)` on the memory a model load mapped (see `hushpen_core::idle`), and on
//! Android the way back: a load there ends with the model in memory.
//!
//! Only Linux has the call. Elsewhere [`page_out`] advises nothing.

use hushpen_core::idle;
use std::ops::Range;
use std::path::Path;

fn mappings() -> Vec<idle::Mapping> {
    std::fs::read_to_string("/proc/self/maps")
        .map(|text| idle::parse_maps(&text))
        .unwrap_or_default()
}

/// Where the model file itself is mapped. No other owner can take these ranges away while the
/// model lives, unlike the anonymous ones [`track`] also finds on Linux, so they can be read.
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
fn file_ranges(path: &Path) -> Vec<Range<usize>> {
    mappings()
        .into_iter()
        .filter(|map| map.readable && Path::new(&map.path).file_name() == path.file_name())
        .map(|map| map.range)
        .collect()
}

/// Runs `load` and returns its value with the ranges it mapped for the model file `path`.
pub fn track<T>(path: &Path, load: impl FnOnce() -> T) -> (T, Vec<Range<usize>>) {
    #[cfg(target_os = "android")]
    return (load(), file_ranges(path));
    #[cfg(not(target_os = "android"))]
    track_new(path, load)
}

#[cfg(not(target_os = "android"))]
fn track_new<T>(path: &Path, load: impl FnOnce() -> T) -> (T, Vec<Range<usize>>) {
    if !hushpen_core::os::Os::current()
        .capabilities(false, false)
        .page_out
    {
        return (load(), Vec::new());
    }
    let before = mappings();
    let value = load();
    let after = mappings();
    let file = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let len = std::fs::metadata(&file).map_or(0, |meta| meta.len());
    let ranges = idle::model_ranges(&before, &after, &file.to_string_lossy(), len);
    (value, ranges)
}

/// Asks the kernel to reclaim `ranges` now and returns the bytes advised.
#[cfg(target_os = "linux")]
pub fn page_out(ranges: &[Range<usize>]) -> std::io::Result<u64> {
    use std::ffi::{c_int, c_void};
    const MADV_PAGEOUT: c_int = 21;
    unsafe extern "C" {
        fn madvise(addr: *mut c_void, len: usize, advice: c_int) -> c_int;
    }
    let mut advised = 0;
    for range in ranges {
        // SAFETY: MADV_PAGEOUT only reclaims pages and keeps their contents (madvise(2)), and
        // `track` took each page-aligned range from this process's own mappings.
        if unsafe { madvise(range.start as *mut c_void, range.len(), MADV_PAGEOUT) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        advised += range.len() as u64;
    }
    Ok(advised)
}

#[cfg(not(target_os = "linux"))]
pub fn page_out(_ranges: &[Range<usize>]) -> std::io::Result<u64> {
    Ok(0)
}

/// Reads `ranges`, the mapped model file, into memory and waits for it. Takes about a
/// millisecond when they are in memory already.
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub fn page_in(ranges: &[Range<usize>]) {
    use std::ffi::{c_int, c_void};
    const MADV_WILLNEED: c_int = 3;
    /// The kernel reads only the start of a longer request.
    const ASK: usize = 256 << 10;
    unsafe extern "C" {
        fn madvise(addr: *mut c_void, len: usize, advice: c_int) -> c_int;
    }
    for range in ranges {
        // Asking for everything first keeps the storage busy: 0.1 s for 500 MB in the Android
        // emulator, against 0.4 s page by page.
        for start in range.clone().step_by(ASK) {
            let len = ASK.min(range.end - start);
            // SAFETY: the advice changes no contents; if it fails, the walk below only takes longer.
            unsafe { madvise(start as *mut c_void, len, MADV_WILLNEED) };
        }
        for page in range.clone().step_by(4096) {
            // SAFETY: `file_ranges` found this readable mapping of the model file, and the caller
            // holds the model that keeps it.
            unsafe { std::ptr::read_volatile(page as *const u8) };
        }
    }
}

#[cfg(not(any(target_os = "android", all(test, target_os = "linux"))))]
pub fn page_in(_ranges: &[Range<usize>]) {}

/// Reads the model file on a thread of its own, for an engine that only mapped it: on the CPU
/// the first dictation then finds it in the file cache and does not wait for the disk. The
/// cache stays reclaimable, so no other program is pushed out of memory for it. Linux and
/// Windows only; a Mac runs these models on the GPU, and a load on Android ends with [`page_in`].
pub fn read_ahead(path: &Path) {
    if cfg!(any(target_os = "linux", target_os = "windows")) {
        let path = path.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("model-read-ahead".into())
            .spawn(move || {
                let read = std::fs::File::open(&path)
                    .and_then(|mut file| std::io::copy(&mut file, &mut std::io::sink()));
                if let Err(error) = read {
                    eprintln!("engine: read ahead failed: {error}");
                }
            });
        if let Err(error) = spawned {
            eprintln!("engine: read ahead failed: {error}");
        }
    }
}

/// Drops the file cache of a model whose weights now sit in GPU memory. On Jetson's shared
/// memory a CUDA allocation does not take file cache back, so the next load failed with RAM
/// still "available". Pages the model still maps stay.
#[cfg(target_os = "linux")]
pub fn drop_file_cache(path: &Path) {
    use std::os::fd::AsRawFd;
    const POSIX_FADV_DONTNEED: std::ffi::c_int = 4;
    unsafe extern "C" {
        fn posix_fadvise(
            fd: std::ffi::c_int,
            offset: i64,
            len: i64,
            advice: std::ffi::c_int,
        ) -> std::ffi::c_int;
    }
    if let Ok(file) = std::fs::File::open(path) {
        // SAFETY: advice on a descriptor this function holds open; a failure only keeps the cache.
        unsafe { posix_fadvise(file.as_raw_fd(), 0, 0, POSIX_FADV_DONTNEED) };
    }
}

#[cfg(not(target_os = "linux"))]
pub fn drop_file_cache(_path: &Path) {}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn resident_kb() -> u64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        status
            .lines()
            .find_map(|line| line.strip_prefix("RssAnon:"))
            .and_then(|rest| rest.trim().trim_end_matches(" kB").trim().parse().ok())
            .unwrap()
    }

    #[test]
    fn a_mapped_model_file_is_found_and_read_into_memory() {
        use std::ffi::{c_int, c_uchar, c_void};
        use std::os::fd::AsRawFd;
        unsafe extern "C" {
            fn mmap(
                addr: *mut c_void,
                len: usize,
                prot: c_int,
                flags: c_int,
                fd: c_int,
                offset: i64,
            ) -> *mut c_void;
            fn munmap(addr: *mut c_void, len: usize) -> c_int;
            fn mincore(addr: *mut c_void, len: usize, seen: *mut c_uchar) -> c_int;
        }
        let file = tempfile::NamedTempFile::new().unwrap();
        // The last page is not full, as in a real model file.
        let len = (32 << 20) + 100;
        std::fs::write(file.path(), vec![7_u8; len]).unwrap();
        file.as_file().sync_all().unwrap();
        drop_file_cache(file.path());
        let (fd, null) = (file.as_file().as_raw_fd(), std::ptr::null_mut());
        // SAFETY: a private, read-only mapping (1, 2) of a file this test holds open.
        let map = unsafe { mmap(null, len, 1, 2, fd, 0) };
        assert_ne!(map as isize, -1);
        let pages = len.div_ceil(4096);
        let resident = || {
            let mut seen = vec![0_u8; pages];
            // SAFETY: the mapping lives until the end of the test, `seen` has a byte for each page.
            assert_eq!(unsafe { mincore(map, len, seen.as_mut_ptr()) }, 0);
            seen.iter().filter(|page| **page & 1 == 1).count()
        };
        let ranges = file_ranges(file.path());
        assert_eq!(ranges.len(), 1);
        assert_eq!(ranges[0], map as usize..map as usize + pages * 4096);
        eprintln!("{} of {pages} pages in memory before the read", resident());
        page_in(&ranges);
        assert_eq!(resident(), pages);
        // SAFETY: nothing uses the mapping after this.
        unsafe { munmap(map, len) };
    }

    #[test]
    fn a_large_buffer_is_found_and_its_pages_out_keep_their_contents() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let len = 64 << 20;
        file.as_file().set_len(len as u64).unwrap();
        let (buffer, ranges) = track(file.path(), || {
            let mut buffer = vec![0_u8; len];
            for (index, byte) in buffer.iter_mut().enumerate() {
                *byte = (index % 251) as u8;
            }
            buffer
        });
        assert!(!ranges.is_empty(), "the 64 MiB buffer is a new mapping");
        let start = buffer.as_ptr() as usize;
        // Other tests run in parallel and may map memory too, so look for the range that holds it.
        assert!(
            ranges
                .iter()
                .any(|r| r.start <= start && r.end >= start + len)
        );
        let before = resident_kb();
        let advised = page_out(&ranges).expect("MADV_PAGEOUT needs Linux 5.4");
        assert!(advised >= (len as u64) / 2);
        let after = resident_kb();
        eprintln!("RssAnon {before} kB -> {after} kB after paging out {advised} bytes");
        assert!(
            buffer
                .iter()
                .enumerate()
                .all(|(i, b)| *b == (i % 251) as u8)
        );
    }
}
