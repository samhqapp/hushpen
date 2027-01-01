//! macOS retained over 500 MB of empty malloc regions across long jobs.
//! Map large Rust buffers directly in the standalone speech worker. The
//! decoder reuses them within a pass, then munmap releases the pages.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr;

struct Buffers;

#[global_allocator]
static BUFFERS: Buffers = Buffers;

fn mapped(layout: Layout) -> bool {
    // Both Intel and Apple Silicon mappings are at least 4 KiB aligned.
    layout.size() >= 128 * 1024 && layout.align() <= 4096
}

#[cfg(test)]
#[test]
fn resizing_across_mapping_boundary_preserves_bytes() {
    let mut data = vec![37u8; 64 * 1024];
    data.resize(256 * 1024, 42);
    assert!(data[..64 * 1024].iter().all(|&b| b == 37));
    data.truncate(80 * 1024);
    data.shrink_to_fit();
    assert!(data[64 * 1024..].iter().all(|&b| b == 42));
}

// SAFETY: allocation and deallocation select the same backend by layout.
// The default realloc copies across the threshold using the old and new layouts.
unsafe impl GlobalAlloc for Buffers {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !mapped(layout) {
            return unsafe { System.alloc(layout) };
        }
        // SAFETY: a private anonymous mapping has no backing file or alias.
        let p = unsafe {
            libc::mmap(
                ptr::null_mut(),
                layout.size(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if p == libc::MAP_FAILED {
            ptr::null_mut()
        } else {
            p.cast()
        }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if mapped(layout) {
            // Anonymous pages are already zeroed.
            unsafe { self.alloc(layout) }
        } else {
            unsafe { System.alloc_zeroed(layout) }
        }
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        if mapped(layout) {
            // SAFETY: GlobalAlloc requires the original pointer and layout.
            unsafe { libc::munmap(p.cast(), layout.size()) };
        } else {
            unsafe { System.dealloc(p, layout) };
        }
    }
}
