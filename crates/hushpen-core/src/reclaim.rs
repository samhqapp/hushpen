//! Release unused allocator pages after a worker drops its temporary buffers.
//! This leaves live allocations, model mappings and the idle policy alone.

/// Call once before the standalone speech worker starts its threads.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code)]
pub fn prepare_speech_heap() {
    if std::env::var_os("MALLOC_ARENA_MAX").is_some()
        || std::env::var_os("GLIBC_TUNABLES").is_some_and(|value| {
            value
                .to_string_lossy()
                .split(':')
                .any(|entry| entry.starts_with("glibc.malloc.arena_max="))
        })
    {
        return;
    }
    unsafe extern "C" {
        fn mallopt(option: i32, value: i32) -> i32;
    }
    // SAFETY: M_ARENA_MAX takes a positive arena count before concurrent allocations.
    const M_ARENA_MAX: i32 = -8;
    unsafe { mallopt(M_ARENA_MAX, 2) };
}

#[allow(unsafe_code)]
pub fn release_unused() {
    // SAFETY: glibc trims free pages in all arenas. Zero requests no extra padding.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        malloc_trim(0);
    }

    // SAFETY: bionic's M_PURGE is available from API 28. The value is ignored.
    #[cfg(target_os = "android")]
    unsafe {
        unsafe extern "C" {
            fn mallopt(option: i32, value: i32) -> i32;
        }
        const M_PURGE: i32 = -101;
        mallopt(M_PURGE, 0);
    }

    // SAFETY: null selects all zones, zero asks for all unused pages.
    #[cfg(target_os = "ios")]
    unsafe {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
        }
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }

    #[cfg(windows)]
    {
        use windows::Win32::System::{
            Memory::{HeapOptimizeResources, HeapSetInformation},
            SystemServices::{
                HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
            },
        };
        let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
            Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
            Flags: 0,
        };
        // SAFETY: null selects the process heaps. The versioned structure lives through the call.
        unsafe {
            let _ = HeapSetInformation(
                None,
                HeapOptimizeResources,
                Some(std::ptr::from_ref(&info).cast()),
                std::mem::size_of_val(&info),
            );
        }
    }
}
