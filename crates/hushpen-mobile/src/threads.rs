//! How many threads a model gets on a phone.

/// More threads than this do not pay on an Android phone.
pub(crate) const MOST: usize = 4;

/// Each thread takes an equal share of the work and waits for the others at every step, so a
/// thread on a slow core holds up the fast ones. With two fast and four slow cores, 5 s of speech
/// took 2.1 s on two threads and 2 to 18 s on four.
pub(crate) fn auto_threads() -> usize {
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    let usual = hushpen_core::threads::auto_threads(cpus);
    match quickest(usual.min(MOST), core_speeds()) {
        Some(count) => count,
        None if cfg!(target_os = "android") => usual.min(MOST),
        None => usual,
    }
}

/// What threads do together is their number times the speed of the slowest core among them. None
/// where the system does not rate its cores.
fn quickest(most: usize, mut speeds: Vec<usize>) -> Option<usize> {
    speeds.sort_unstable_by(|a, b| b.cmp(a));
    (1..=most.min(speeds.len())).max_by_key(|&count| count * speeds[count - 1])
}

/// Each core's speed as Android's kernel rates it, 1024 for the fastest. iOS has no such list.
fn core_speeds() -> Vec<usize> {
    (0..)
        .map_while(|cpu| {
            let file = format!("/sys/devices/system/cpu/cpu{cpu}/cpu_capacity");
            std::fs::read_to_string(file).ok()?.trim().parse().ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_cores_get_no_thread() {
        let phone = |clusters: &[(usize, usize)]| {
            let speeds = clusters.iter().flat_map(|&(n, speed)| vec![speed; n]);
            quickest(MOST, speeds.collect())
        };
        assert_eq!(phone(&[(4, 252), (4, 1024)]), Some(4));
        assert_eq!(phone(&[(6, 290), (2, 1024)]), Some(2));
        assert_eq!(phone(&[(4, 325), (3, 871), (1, 1024)]), Some(4));
        assert_eq!(phone(&[(8, 1024)]), Some(4));
        assert_eq!(phone(&[]), None);
        assert_eq!(quickest(3, vec![1024; 4]), Some(3));
    }
}
