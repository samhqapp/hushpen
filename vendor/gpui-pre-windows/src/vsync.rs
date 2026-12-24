use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use gpui_util::ResultExt;
use parking_lot::{Condvar, Mutex};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo},
    System::Performance::QueryPerformanceFrequency,
};

static QPC_TICKS_PER_SECOND: LazyLock<u64> = LazyLock::new(|| {
    let mut frequency = 0;
    // On systems that run Windows XP or later, the function will always succeed and
    // will thus never return zero.
    unsafe { QueryPerformanceFrequency(&mut frequency).unwrap() };
    frequency as u64
});

const VSYNC_INTERVAL_THRESHOLD: Duration = Duration::from_millis(1);
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666); // ~60Hz

// Hushpen patch: upstream invalidates every window on every vsync for as long as the app
// runs, also while nothing changes or no window is visible. That kept the UI thread at about
// 3% of a core all day. The vsync thread now sleeps until a window asks for a frame.
pub(crate) static FRAME_DEMAND: FrameDemand = FrameDemand::new();

/// How long the vsync thread keeps ticking after the last request. As long as GPUI keeps
/// presenting after high-rate input (`InputRateTracker::sustain_duration`).
const FRAME_LINGER: Duration = Duration::from_secs(1);
/// The tick of an idle app: finds a lost GPU device and heals a request that got lost.
const IDLE_TICK: Duration = Duration::from_secs(1);

pub(crate) struct FrameDemand {
    until: Mutex<Option<Instant>>,
    wake: Condvar,
}

impl FrameDemand {
    const fn new() -> Self {
        Self {
            until: Mutex::new(None),
            wake: Condvar::new(),
        }
    }

    /// Asks for frames from the next vsync on. Cheap enough for every input message.
    pub(crate) fn request(&self) {
        *self.until.lock() = Some(Instant::now() + FRAME_LINGER);
        self.wake.notify_one();
    }

    /// Returns at once while frames are wanted, else on the next request or idle tick.
    pub(crate) fn wait(&self) {
        let mut until = self.until.lock();
        if until.is_none_or(|until| until <= Instant::now()) {
            self.wake.wait_for(&mut until, IDLE_TICK);
        }
    }
}

pub(crate) struct VSyncProvider {
    interval: Duration,
    f: Box<dyn Fn() -> bool>,
}

impl VSyncProvider {
    pub(crate) fn new() -> Self {
        let interval = get_dwm_interval()
            .context("Failed to get DWM interval")
            .log_err()
            .unwrap_or(DEFAULT_VSYNC_INTERVAL);
        let f = Box::new(|| unsafe { DwmFlush().is_ok() });
        Self { interval, f }
    }

    pub(crate) fn wait_for_vsync(&self) {
        let vsync_start = Instant::now();
        let wait_succeeded = (self.f)();
        let elapsed = vsync_start.elapsed();
        // DwmFlush and DCompositionWaitForCompositorClock returns very early
        // instead of waiting until vblank when the monitor goes to sleep or is
        // unplugged (nothing to present due to desktop occlusion). We use 1ms as
        // a threshold for the duration of the wait functions and fallback to
        // Sleep() if it returns before that. This could happen during normal
        // operation for the first call after the vsync thread becomes non-idle,
        // but it shouldn't happen often.
        if !wait_succeeded || elapsed < VSYNC_INTERVAL_THRESHOLD {
            log::trace!("VSyncProvider::wait_for_vsync() took less time than expected");
            std::thread::sleep(self.interval);
        }
    }
}

fn get_dwm_interval() -> Result<Duration> {
    let mut timing_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing_info) }?;
    let interval = retrieve_duration(timing_info.qpcRefreshPeriod, *QPC_TICKS_PER_SECOND);
    // Check for interval values that are impossibly low. A 29 microsecond
    // interval was seen (from a qpcRefreshPeriod of 60).
    if interval < VSYNC_INTERVAL_THRESHOLD {
        Ok(retrieve_duration(
            timing_info.rateRefresh.uiDenominator as u64,
            timing_info.rateRefresh.uiNumerator as u64,
        ))
    } else {
        Ok(interval)
    }
}

#[inline]
fn retrieve_duration(counts: u64, ticks_per_second: u64) -> Duration {
    // Hushpen patch: upstream divided the ticks by 1,000,000 first. For a refresh rate, such as
    // 60 ticks a second, that is 0, and the division by it ended the display thread.
    if ticks_per_second == 0 {
        return DEFAULT_VSYNC_INTERVAL;
    }
    let micros = u128::from(counts) * 1_000_000 / u128::from(ticks_per_second);
    Duration::from_micros(micros as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refresh_rate_gives_the_length_of_a_frame() {
        assert_eq!(retrieve_duration(1, 60), Duration::from_micros(16_666));
        assert_eq!(
            retrieve_duration(138_888, 10_000_000),
            Duration::from_micros(13_888)
        );
        assert_eq!(retrieve_duration(1, 0), DEFAULT_VSYNC_INTERVAL);
    }
}
