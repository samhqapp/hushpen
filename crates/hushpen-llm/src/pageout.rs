//! Native memory queries for model loading and `madvise(MADV_PAGEOUT)` on mapped weights.
//!
//! Only Linux has the call. Elsewhere [`track`] finds nothing and [`page_out`] advises nothing.
//! `hushpen-engine` has the same module for whisper.cpp; this worker cannot link that crate.

use hushpen_core::idle;
use std::ops::Range;
use std::path::Path;

/// Free bytes and maximum buffer size on the Vulkan device selected for this worker.
#[cfg(all(windows, feature = "vulkan"))]
pub fn gpu_capacity() -> (usize, usize) {
    use llama_cpp_sys_2 as sys;
    let mut free = 0;
    let mut total = 0;
    // SAFETY: the process-wide llama backend is initialized and owns both
    // the selected device and its default buffer type throughout this call.
    let block = unsafe {
        let mut device = sys::ggml_backend_dev_by_type(sys::GGML_BACKEND_DEVICE_TYPE_GPU);
        if device.is_null() {
            device = sys::ggml_backend_dev_by_type(sys::GGML_BACKEND_DEVICE_TYPE_IGPU);
        }
        if device.is_null() {
            return (0, 0);
        }
        sys::ggml_backend_dev_memory(device, &mut free, &mut total);
        let buffers = sys::ggml_backend_dev_buffer_type(device);
        if buffers.is_null() {
            return (0, 0);
        }
        sys::ggml_backend_buft_get_max_size(buffers)
    };
    // The driver budget can be below current use, making the unsigned difference wrap.
    (if free <= total { free } else { 0 }, block)
}

fn mappings() -> Vec<idle::Mapping> {
    std::fs::read_to_string("/proc/self/maps")
        .map(|text| idle::parse_maps(&text))
        .unwrap_or_default()
}

/// Runs `load` and returns its value with the ranges it mapped for the model file `path`.
pub fn track<T>(path: &Path, load: impl FnOnce() -> T) -> (T, Vec<Range<usize>>) {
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

    #[test]
    fn a_large_buffer_is_found_and_its_pages_out_keep_their_contents() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let len = 64 << 20;
        file.as_file().set_len(len as u64).unwrap();
        let (buffer, ranges) = track(file.path(), || {
            (0..len)
                .map(|index| (index % 251) as u8)
                .collect::<Vec<u8>>()
        });
        let start = buffer.as_ptr() as usize;
        assert!(
            ranges
                .iter()
                .any(|r| r.start <= start && r.end >= start + len)
        );
        assert!(page_out(&ranges).expect("MADV_PAGEOUT needs Linux 5.4") >= len as u64);
        assert!(
            buffer
                .iter()
                .enumerate()
                .all(|(i, b)| *b == (i % 251) as u8)
        );
    }
}
