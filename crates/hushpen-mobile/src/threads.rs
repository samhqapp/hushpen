//! How many threads a model gets on a phone.

/// More threads than this do not pay on an Android phone.
pub(crate) const MOST: usize = 4;

/// Each thread takes an equal share of the work and waits for the others at every step, so a
/// thread on a slow core holds up the fast ones. With two fast and four slow cores, 5 s of speech
/// took 2.1 s on two threads and 2 to 18 s on four.
pub(crate) fn auto_threads() -> usize {
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    let usual = hushpen_core::threads::auto_threads(cpus);
    // iOS says nothing about its cores.
    if !cfg!(target_os = "android") {
        return usual;
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let read = |name: &str| -> Vec<usize> {
        allowed(&status)
            .filter_map(|cpu| {
                let file = format!("/sys/devices/system/cpu/cpu{cpu}/{name}");
                std::fs::read_to_string(file).ok()?.trim().parse().ok()
            })
            .collect()
    };
    quickest(
        usual.min(MOST),
        read("cpu_capacity"),
        &read("cpufreq/cpuinfo_max_freq"),
    )
}

/// How many threads clean a text. Its app moves something on the screen meanwhile, and a thread that
/// loses its core to that holds up the others. On four equal cores under a keyboard that Android
/// drew without a graphics chip, one sentence took 21 s on two threads and more than 33 s on three.
/// With nothing to draw it took 8.0 s and 7.7 s.
pub(crate) fn cleanup_threads() -> usize {
    beside_the_screen(
        cfg!(target_os = "ios"),
        auto_threads(),
        std::thread::available_parallelism().map_or(2, usize::from),
    )
}

/// Two cores stay free for the screen, where that leaves two for the model, and the model never
/// takes a fourth thread: the screen draws on a fast core too. Under the keyboard's moving line a
/// Galaxy Tab S9 FE, with four fast and four slow cores, cleaned five paragraphs in 17 s on four
/// threads and 15 s on three. With the keyboard closed it took 12 s on either. iOS has a graphics
/// chip for both.
fn beside_the_screen(ios: bool, threads: usize, cpus: usize) -> usize {
    if ios {
        return threads;
    }
    threads.min(MOST - 1).min(cpus.saturating_sub(2).max(2))
}

/// `speeds` are the ratings of the kernel, 1024 for the fastest core. `clocks` are the highest
/// clock speeds.
fn quickest(most: usize, mut speeds: Vec<usize>, clocks: &[usize]) -> usize {
    speeds.sort_unstable_by(|a, b| b.cmp(a));
    // A kernel that does not know its cores rates them all the same, or not at all. Then the
    // clocks tell the fast ones. Two threads are the safe choice: at worst they take half as long
    // again as four.
    if speeds.first() == speeds.last() {
        let top = clocks.iter().max();
        let fast = clocks.iter().filter(|&clock| Some(clock) == top).count();
        return fast.max(2).min(most);
    }
    // What threads do together is their number times the speed of the slowest core among them.
    // Slow cores hold the others up more than that says, so another thread has to bring a quarter.
    let work = |count: usize| count * speeds[count - 1];
    (1..=most.min(speeds.len()))
        .reduce(|best, count| {
            if 4 * work(count) >= 5 * work(best) {
                count
            } else {
                best
            }
        })
        .unwrap_or(1)
}

/// The cores that Android gives this app, from a line such as `Cpus_allowed_list: 0-3,6`. It keeps
/// some from apps it finds less important.
fn allowed(status: &str) -> impl Iterator<Item = usize> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .unwrap_or_default()
        .split(',')
        .filter_map(|part| {
            let part = part.trim();
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            Some(first.parse().ok()?..=last.parse().ok()?)
        })
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_cores_get_no_thread() {
        // How many cores, their rating, their clock.
        let phone = |clusters: &[(usize, usize, usize)]| {
            let speeds = clusters.iter().flat_map(|&(n, speed, _)| vec![speed; n]);
            let clocks = clusters.iter().flat_map(|&(n, _, clock)| vec![clock; n]);
            quickest(MOST, speeds.collect(), &clocks.collect::<Vec<_>>())
        };
        assert_eq!(phone(&[(4, 252, 2000), (4, 1024, 2400)]), 4);
        assert_eq!(phone(&[(6, 290, 2000), (2, 1024, 2400)]), 2);
        assert_eq!(phone(&[(6, 578, 2000), (2, 1024, 2000)]), 2);
        assert_eq!(phone(&[(4, 325, 1800), (3, 871, 2400), (1, 1024, 2900)]), 4);
        assert_eq!(phone(&[(8, 1024, 1800)]), 4);
        assert_eq!(quickest(3, vec![1024; 4], &[2000; 4]), 3);
    }

    #[test]
    fn a_cleanup_leaves_room_for_the_screen() {
        let android = |threads, cpus| beside_the_screen(false, threads, cpus);
        assert_eq!(android(3, 4), 2);
        assert_eq!(android(4, 5), 3);
        assert_eq!(android(4, 8), 3);
        assert_eq!(android(3, 8), 3);
        assert_eq!(android(2, 2), 2);
        assert_eq!(android(1, 8), 1);
    }

    #[test]
    fn an_iphone_cleanup_keeps_its_threads() {
        assert_eq!(beside_the_screen(true, 4, 8), 4);
        assert_eq!(beside_the_screen(true, 3, 4), 3);
    }

    #[test]
    fn cores_without_a_rating_count_by_their_clock() {
        let clocks = [1800, 1800, 1800, 1800, 1800, 1800, 2000, 2000];
        assert_eq!(quickest(MOST, vec![1024; 8], &clocks), 2);
        assert_eq!(quickest(MOST, vec![], &clocks), 2);
        assert_eq!(
            quickest(MOST, vec![], &[1800, 1800, 2300, 2300, 2300, 2300]),
            4
        );
        assert_eq!(quickest(MOST, vec![], &[1800, 2400, 2800]), 2);
        assert_eq!(quickest(MOST, vec![], &[]), 2);
        assert_eq!(quickest(1, vec![], &[]), 1);
    }

    #[test]
    fn only_the_cores_android_gives_the_app_count() {
        let cores = |list: &str| -> Vec<usize> {
            allowed(&format!("Name:\thushpen\nCpus_allowed_list:\t{list}\n")).collect()
        };
        assert_eq!(cores("0-7"), [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(cores("0-3,6"), [0, 1, 2, 3, 6]);
        assert_eq!(cores("5"), [5]);
        assert_eq!(cores(""), [0; 0]);
        assert_eq!(allowed("").count(), 0);
    }
}
