//! Spreads the work of the models over time while the iPhone app is in the background.
//!
//! iOS ends an app in the background that uses more than 48 s of CPU time within 60 s. A model on
//! four threads uses that up in 13 s, and a dictation of five minutes needs up to 167 s of it. So
//! each step of a model waits here until it fits. A short dictation never waits.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
/// What the app may use in one window. The rest up to 48 s is for a step that takes longer than the
/// ones before it.
const BUDGET: Duration = Duration::from_secs(45);
/// What a step may take before one was measured.
const FIRST_STEP: Duration = Duration::from_secs(8);
/// A step that needs more than this alone may still run once the window is nearly free.
const LONGEST_STEP: Duration = Duration::from_secs(36);
const CHECK: Duration = Duration::from_millis(100);

static ON: AtomicBool = AtomicBool::new(false);
static SKIPS: AtomicU64 = AtomicU64::new(0);
static PACE: Mutex<Pace> = Mutex::new(Pace::new());

/// Turns the limit on when the app goes to the background, and off when it comes back.
pub fn set(on: bool) {
    ON.store(on, Ordering::Release);
}

/// Ends a wait that runs now, so that a cancelled job sees its cancel.
pub fn skip() {
    SKIPS.fetch_add(1, Ordering::AcqRel);
}

/// Called before each step of a model. Returns at once unless the app is in the background and the
/// step would take it over the limit.
pub fn wait() {
    if !ON.load(Ordering::Acquire) {
        return;
    }
    let skips = SKIPS.load(Ordering::Acquire);
    loop {
        // The speech engine and the cleanup model wait here from their own threads. Both readings are taken under the
        // lock, so the samples come in the order of their time and CPU time.
        let ready = {
            let mut pace = PACE.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(used) = cpu_time() else { return };
            pace.ready(now(), used)
        };
        if ready || !ON.load(Ordering::Acquire) || SKIPS.load(Ordering::Acquire) != skips {
            return;
        }
        std::thread::sleep(CHECK);
    }
}

fn now() -> Duration {
    static START: Mutex<Option<Instant>> = Mutex::new(None);
    START
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(Instant::now)
        .elapsed()
}

struct Sample {
    at: Duration,
    /// The CPU time of the app up to then.
    used: Duration,
    /// What the step that ended here took.
    step: Duration,
}

struct Pace {
    samples: VecDeque<Sample>,
    /// The CPU time at the start of the step that runs.
    began: Option<Duration>,
}

impl Pace {
    const fn new() -> Self {
        Self {
            samples: VecDeque::new(),
            began: None,
        }
    }

    /// Whether the next step may start `now`, after the app used `used` of CPU time.
    fn ready(&mut self, now: Duration, used: Duration) -> bool {
        let step = self
            .began
            .take()
            .map_or(Duration::ZERO, |began| used.saturating_sub(began));
        self.samples.push_back(Sample {
            at: now,
            used,
            step,
        });
        let from = now.saturating_sub(WINDOW);
        // One sample from before the window stays, to know the use at its start.
        while self.samples.get(1).is_some_and(|sample| sample.at <= from) {
            self.samples.pop_front();
        }
        let next = self
            .samples
            .iter()
            .map(|sample| sample.step)
            .max()
            .filter(|step| !step.is_zero())
            .unwrap_or(FIRST_STEP)
            .min(LONGEST_STEP);
        let ready = used.saturating_sub(self.used_at(from)) + next <= BUDGET;
        if ready {
            self.began = Some(used);
        }
        ready
    }

    /// The CPU time at `at`, on a straight line between the samples around it. Never panics: it runs under a C function,
    /// where a panic ends the app.
    fn used_at(&self, at: Duration) -> Duration {
        let (Some(first), second) = (self.samples.front(), self.samples.get(1)) else {
            return Duration::ZERO;
        };
        match second {
            Some(second) if at > first.at => {
                // Not negative, and 1 when the two samples have the same time (NaN and infinity become 1).
                let part = ((at - first.at).as_secs_f64()
                    / second.at.saturating_sub(first.at).as_secs_f64())
                .min(1.0);
                first.used + second.used.saturating_sub(first.used).mul_f64(part)
            }
            _ => first.used,
        }
    }
}

/// The CPU time of all threads of this process.
#[cfg(unix)]
#[allow(unsafe_code)]
fn cpu_time() -> Option<Duration> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is live for the call, which only writes to it.
    let code = unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &raw mut time) };
    (code == 0).then(|| {
        Duration::new(
            u64::try_from(time.tv_sec).unwrap_or(0),
            u32::try_from(time.tv_nsec).unwrap_or(0),
        )
    })
}

/// Only iOS has the limit.
#[cfg(not(unix))]
fn cpu_time() -> Option<Duration> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs steps of `cpu` seconds on four threads. Returns when the last one ended, and the most CPU
    /// time that any 60 s held.
    fn run(steps: &[f64]) -> (f64, f64) {
        let mut pace = Pace::new();
        let (mut now, mut used) = (100.0, 5.0);
        let mut line = vec![(0.0, 5.0), (now, used)];
        for step in steps {
            while !pace.ready(Duration::from_secs_f64(now), Duration::from_secs_f64(used)) {
                now += 0.1;
            }
            line.push((now, used));
            now += step / 4.0;
            used += step;
            line.push((now, used));
        }
        let used_at = |at: f64| {
            let after = line.iter().position(|point| point.0 >= at).unwrap_or(0);
            let (a, b) = (line[after.saturating_sub(1)], line[after]);
            if b.0 > a.0 {
                a.1 + (b.1 - a.1) * (at - a.0) / (b.0 - a.0)
            } else {
                b.1
            }
        };
        let most = line
            .iter()
            .filter(|point| point.0 >= 60.0)
            .map(|point| point.1 - used_at(point.0 - 60.0))
            .fold(0.0, f64::max);
        (now - 100.0, most)
    }

    #[test]
    fn a_short_dictation_does_not_wait() {
        let (took, _) = run(&[6.0, 0.5, 0.5, 6.0, 0.5]);
        assert!(took < 3.5, "{took}");
    }

    #[test]
    fn a_long_dictation_stays_under_the_limit_of_ios_and_ends() {
        // Five minutes of speech with the slowest model measured: 167 s of CPU time.
        for step in [2.0, 7.0, 12.0, 19.0] {
            let steps = vec![step; (167.0 / step) as usize];
            let (took, most) = run(&steps);
            assert!(most < 46.0, "steps of {step} s used {most} s");
            assert!(took < 290.0, "steps of {step} s took {took} s");
        }
    }

    #[test]
    fn a_step_longer_than_expected_does_not_pass_the_limit() {
        let mut steps = vec![1.0; 34];
        steps.push(12.0);
        let (_, most) = run(&steps);
        assert!(most <= 48.0, "{most}");
    }

    #[test]
    fn a_step_too_long_for_the_window_still_runs() {
        let (took, _) = run(&[60.0, 60.0]);
        assert!(took < 150.0, "{took}");
    }

    #[test]
    fn a_long_rest_before_counts_for_little() {
        let mut pace = Pace::new();
        assert!(pace.ready(Duration::ZERO, Duration::ZERO));
        // Ten minutes with the microphone open, at 5% of a core.
        assert!(pace.ready(Duration::from_secs(600), Duration::from_secs(30)));
    }

    #[test]
    fn samples_out_of_order_do_not_panic() {
        let mut pace = Pace::new();
        assert!(pace.ready(Duration::ZERO, Duration::from_secs(10)));
        // Less CPU time at a later moment, and then an earlier moment.
        pace.ready(Duration::from_secs(100), Duration::from_secs(5));
        pace.ready(Duration::from_secs(90), Duration::from_secs(6));
    }

    #[test]
    fn the_limit_is_off_until_the_app_is_in_the_background() {
        let began = Instant::now();
        for _ in 0..1000 {
            wait();
        }
        assert!(began.elapsed() < Duration::from_secs(1));
    }
}
