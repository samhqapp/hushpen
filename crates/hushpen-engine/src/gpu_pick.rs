//! Picks the device the model workers run on (D-65), by measurement, not by name.
//!
//! On the first worker start with a new GPU list, the app runs `hushpen-asr --probe-devices`
//! once for each GPU, with only that GPU visible. Each run times a small fixed graph on the GPU
//! and on the CPU. The fastest wins; the CPU wins when it is faster than every GPU. The pick is
//! saved under the GPU list (and the app version), so later starts reuse it. Speech and cleanup
//! workers then see only the winner, or run on the CPU. A GPU whose probe fails or crashes is
//! skipped, so a broken driver ends up on the CPU.
//!
//! A host owner can override the pick with one GPU or the CPU ([`set_choice`]); workers started
//! after that run there.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The GPU API this build uses, as the Runs on row names it.
const BACKEND: &str = if cfg!(feature = "cuda") {
    "CUDA"
} else {
    "Vulkan"
};
/// Shows the workers one device; the engines then take the first GPU they see.
const VISIBLE: &str = if cfg!(feature = "cuda") {
    "CUDA_VISIBLE_DEVICES"
} else {
    "GGML_VK_VISIBLE_DEVICES"
};
/// More GPUs than a computer has; the probe stops at the first index with none.
const MAX_GPUS: usize = 8;
/// One probe compiles its shaders the first time; a hung driver must not hold the app.
const PROBE_WAIT: Duration = Duration::from_secs(60);

/// Where the workers run.
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    Cpu,
    /// `index` counts the devices of [`BACKEND`]; `name` is the driver's device name.
    Gpu {
        index: usize,
        name: String,
    },
}

/// A GPU the probe found: its index among the [`BACKEND`] devices and the driver's name.
#[derive(Debug, Clone, PartialEq)]
pub struct Gpu {
    pub index: usize,
    pub name: String,
    /// Built into the processor (Vega 8), not a card of its own (RX 570).
    pub integrated: bool,
}

/// One probe run: the CPU time, and the visible GPU with its time when there is one.
#[derive(Debug, Clone, PartialEq)]
struct Probe {
    cpu_ms: Option<f64>,
    gpu: Option<(Gpu, f64)>,
}

/// The measured pick and every GPU that answered the probe.
#[derive(Debug, Clone, PartialEq)]
struct Measured {
    pick: Pick,
    gpus: Vec<Gpu>,
}

static ASR: OnceLock<PathBuf> = OnceLock::new();
static MEASURED: OnceLock<Measured> = OnceLock::new();
/// The owner's override of the measured pick; `None` is Auto.
static CHOICE: Mutex<Option<Pick>> = Mutex::new(None);

/// Names the `hushpen-asr` file that runs the probe. The app and the host call it before they
/// start a model worker; later calls do nothing.
pub fn configure(asr: PathBuf) {
    let _ = ASR.set(asr);
}

/// The environment a model worker starts with. The first call measures (a few seconds, once
/// per GPU list) and blocks other callers until the pick is made.
pub fn worker_env() -> Vec<(&'static str, String)> {
    if !cfg!(any(feature = "vulkan", feature = "cuda")) || crate::gpu_disabled_by_env() {
        return Vec::new();
    }
    let Some(measured) = measured() else {
        return Vec::new();
    };
    match lock_choice()
        .clone()
        .unwrap_or_else(|| measured.pick.clone())
    {
        Pick::Gpu { index, .. } => vec![(VISIBLE, index.to_string())],
        Pick::Cpu => vec![("HUSHPEN_DISABLE_GPU", "1".to_owned())],
    }
}

/// The measurement, made on the first call (a few seconds, once per GPU list).
fn measured() -> Option<&'static Measured> {
    if !cfg!(any(feature = "vulkan", feature = "cuda")) {
        return None;
    }
    let asr = ASR.get()?;
    Some(MEASURED.get_or_init(|| choose(asr)))
}

fn lock_choice() -> std::sync::MutexGuard<'static, Option<Pick>> {
    CHOICE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The GPUs this computer can run models on; empty without a GPU build.
pub fn gpus() -> Vec<Gpu> {
    measured()
        .map(|measured| measured.gpus.clone())
        .unwrap_or_default()
}

/// The owner's device for workers started from now on; `None` goes back to the measured pick.
pub fn set_choice(choice: Option<Pick>) {
    *lock_choice() = choice;
}

/// The device workers start on now, without measuring.
fn current() -> Option<Pick> {
    lock_choice()
        .clone()
        .or_else(|| MEASURED.get().map(|measured| measured.pick.clone()))
}

/// The device a model loaded `gpu` or not runs on, as the engine log names it:
/// "AMD Radeon RX 570 Series", "CPU", or "GPU (Metal)" on a Mac.
pub fn device(gpu: bool) -> String {
    match (gpu, current()) {
        (false, _) | (true, Some(Pick::Cpu)) => "CPU".to_owned(),
        (true, Some(Pick::Gpu { name, .. })) => display_name(&name),
        (true, None) if cfg!(target_vendor = "apple") => "GPU (Metal)".to_owned(),
        (true, None) => "GPU".to_owned(),
    }
}

/// "AMD Radeon RX 570 Series (RADV POLARIS10)" -> "AMD Radeon RX 570 Series": the driver goes.
pub fn display_name(name: &str) -> String {
    name.split(" (").next().unwrap_or(name).trim().to_owned()
}

/// What the Runs on row says for a model loaded `gpu` or not: "GPU (Vulkan, RX 570) and CPU".
pub fn processor(gpu: bool) -> String {
    match (gpu, current()) {
        (false, _) | (true, Some(Pick::Cpu)) => "CPU".to_owned(),
        (true, Some(Pick::Gpu { name, .. })) => {
            format!("GPU ({BACKEND}, {}) and CPU", short_name(&name))
        }
        (true, None) => "GPU and CPU".to_owned(),
    }
}

/// The saved pick for this GPU list, else a new measurement that is then saved.
fn choose(asr: &Path) -> Measured {
    let key = cache_key(&gpu_cards(), hushpen_core::BUILD_VERSION);
    let cache = cache_file();
    if let Some(measured) = cache.as_deref().and_then(|file| read_cache(file, &key)) {
        return measured;
    }
    let mut cpu_ms = None;
    let mut timed = Vec::new();
    for index in 0..MAX_GPUS {
        let Some(probe) = run_probe(asr, index) else {
            continue;
        };
        cpu_ms = cpu_ms.or(probe.cpu_ms);
        match probe.gpu {
            Some((gpu, ms)) => timed.push((Gpu { index, ..gpu }, ms)),
            None => break,
        }
    }
    let pick = best(cpu_ms, &timed);
    eprintln!("gpu pick: {pick:?} (cpu {cpu_ms:?} ms, gpus {timed:?})");
    if let Some(file) = cache {
        let value = serde_json::json!({
            "key": key,
            "index": match &pick { Pick::Gpu { index, .. } => Some(*index), Pick::Cpu => None },
            "name": match &pick { Pick::Gpu { name, .. } => name.as_str(), Pick::Cpu => "" },
            "cpu_ms": cpu_ms,
            "gpus": timed
                .iter()
                .map(|(gpu, ms)| serde_json::json!([gpu.index, gpu.name, ms, gpu.integrated]))
                .collect::<Vec<_>>(),
        });
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&file, value.to_string());
    }
    Measured {
        pick,
        gpus: timed.into_iter().map(|(gpu, _)| gpu).collect(),
    }
}

/// The fastest GPU when it beats the CPU; a missing CPU time lets any GPU win.
fn best(cpu_ms: Option<f64>, gpus: &[(Gpu, f64)]) -> Pick {
    let fastest = gpus
        .iter()
        .filter(|(_, ms)| *ms > 0.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match fastest {
        Some((gpu, ms)) if cpu_ms.is_none_or(|cpu| *ms < cpu) => Pick::Gpu {
            index: gpu.index,
            name: gpu.name.clone(),
        },
        _ => Pick::Cpu,
    }
}

/// "v2": the saved GPU list carries whether each GPU is integrated.
fn cache_key(cards: &[String], version: &str) -> String {
    format!("{BACKEND} v2 {version} {}", cards.join(","))
}

/// The display cards the kernel lists, such as "0x1002:0x67df", sorted.
fn gpu_cards() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut cards: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("card") && !name.contains('-')
        })
        .filter_map(|entry| {
            let device = entry.path().join("device");
            let read = |file: &str| std::fs::read_to_string(device.join(file)).ok();
            Some(format!(
                "{}:{}",
                read("vendor")?.trim(),
                read("device")?.trim()
            ))
        })
        .collect();
    cards.sort();
    cards
}

fn cache_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join("hushpen").join("gpu-pick.json"))
}

fn read_cache(file: &Path, key: &str) -> Option<Measured> {
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    if value.get("key")?.as_str()? != key {
        return None;
    }
    let pick = match value.get("index")?.as_u64() {
        Some(index) => Pick::Gpu {
            index: usize::try_from(index).ok()?,
            name: value.get("name")?.as_str()?.to_owned(),
        },
        None => Pick::Cpu,
    };
    let gpus = value
        .get("gpus")?
        .as_array()?
        .iter()
        .map(|gpu| {
            Some(Gpu {
                index: usize::try_from(gpu.get(0)?.as_u64()?).ok()?,
                name: gpu.get(1)?.as_str()?.to_owned(),
                integrated: gpu.get(3)?.as_bool()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Measured { pick, gpus })
}

/// Runs one probe with only GPU `index` visible. None when it fails, crashes or hangs.
fn run_probe(asr: &Path, index: usize) -> Option<Probe> {
    let mut child = Command::new(asr)
        .arg("--probe-devices")
        .env(VISIBLE, index.to_string())
        .env_remove("HUSHPEN_DISABLE_GPU")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + PROBE_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_probe(String::from_utf8_lossy(&output.stdout).lines().last()?)
}

fn parse_probe(line: &str) -> Option<Probe> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let ms = |field: &str| value.get(field).and_then(serde_json::Value::as_f64);
    let gpu = value
        .get("gpu")
        .and_then(serde_json::Value::as_str)
        .zip(ms("gpu_ms"))
        .map(|(name, ms)| {
            let gpu = Gpu {
                index: 0,
                name: name.to_owned(),
                integrated: value["gpu_integrated"].as_bool().unwrap_or(false),
            };
            (gpu, ms)
        });
    Some(Probe {
        cpu_ms: ms("cpu_ms"),
        gpu,
    })
}

/// `hushpen-asr --probe-devices`: one JSON line with the CPU time and the first GPU's.
pub(crate) fn probe_main() -> std::process::ExitCode {
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    let threads = i32::try_from(hushpen_core::threads::auto_threads(cpus)).unwrap_or(4);
    let measure = |gpu: bool| {
        let mut name = [0 as std::os::raw::c_char; 256];
        let mut integrated = false;
        // SAFETY: the buffer and the flag live through the call; the length goes with the buffer.
        let ms = unsafe {
            whisper_rs_sys::hushpen_device_probe(
                gpu,
                threads,
                name.as_mut_ptr(),
                name.len(),
                &raw mut integrated,
            )
        };
        // SAFETY: the probe writes a NUL-terminated string within the buffer.
        let name = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
        (ms > 0.0).then(|| (name.to_string_lossy().into_owned(), ms, integrated))
    };
    crate::whisper::quiet_native_logs();
    let gpu = measure(true);
    let cpu = measure(false);
    println!(
        "{}",
        serde_json::json!({
            "cpu_ms": cpu.map(|(_, ms, _)| ms),
            "gpu": gpu.as_ref().map(|(name, _, _)| name),
            "gpu_ms": gpu.as_ref().map(|(_, ms, _)| ms),
            "gpu_integrated": gpu.map(|(_, _, integrated)| integrated),
        })
    );
    std::process::ExitCode::SUCCESS
}

/// "AMD Radeon RX 570 Series (RADV POLARIS10)" -> "RX 570": the model, without the maker,
/// the brand and the driver.
fn short_name(name: &str) -> String {
    let base = name.split(" (").next().unwrap_or(name);
    let noise = [
        "AMD", "Radeon", "NVIDIA", "GeForce", "Intel(R)", "Intel", "Series", "Graphics",
    ];
    let words: Vec<&str> = base
        .split_whitespace()
        .filter(|word| !noise.contains(word))
        .collect();
    if words.is_empty() {
        base.trim().to_owned()
    } else {
        words.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(index: usize, name: &str, ms: f64) -> (Gpu, f64) {
        let gpu = Gpu {
            index,
            name: name.to_owned(),
            integrated: name.contains("Vega"),
        };
        (gpu, ms)
    }

    #[test]
    fn the_fastest_device_wins_and_the_cpu_wins_when_it_beats_every_gpu() {
        let gpus = [gpu(0, "RX 570", 8.0), gpu(1, "Vega 8", 30.0)];
        assert_eq!(
            best(Some(90.0), &gpus),
            Pick::Gpu {
                index: 0,
                name: "RX 570".into()
            }
        );
        assert_eq!(best(Some(5.0), &gpus), Pick::Cpu);
        assert_eq!(best(Some(5.0), &[]), Pick::Cpu);
        // No CPU time (its probe failed): any working GPU beats nothing.
        assert_eq!(
            best(None, &[gpu(1, "Vega 8", 30.0)]),
            Pick::Gpu {
                index: 1,
                name: "Vega 8".into()
            }
        );
        // A failed GPU run never wins.
        assert_eq!(best(Some(50.0), &[gpu(0, "RX 570", -1.0)]), Pick::Cpu);
    }

    #[test]
    fn the_cache_key_changes_with_the_gpu_list_and_the_version() {
        let one = cache_key(&["0x1002:0x67df".into()], "2.6.0");
        let two = cache_key(&["0x1002:0x15dd".into(), "0x1002:0x67df".into()], "2.6.0");
        assert_ne!(one, two);
        assert_ne!(one, cache_key(&["0x1002:0x67df".into()], "2.6.1"));
        assert_eq!(one, cache_key(&["0x1002:0x67df".into()], "2.6.0"));
    }

    #[test]
    fn a_saved_pick_is_used_only_for_its_own_key() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("gpu-pick.json");
        std::fs::write(
            &file,
            r#"{"key":"k","index":1,"name":"Vega 8","gpus":[[0,"RX 570",8.0,false],[1,"Vega 8",30.0,true]]}"#,
        )
        .unwrap();
        assert_eq!(
            read_cache(&file, "k"),
            Some(Measured {
                pick: Pick::Gpu {
                    index: 1,
                    name: "Vega 8".into()
                },
                gpus: vec![gpu(0, "RX 570", 0.0).0, gpu(1, "Vega 8", 0.0).0],
            })
        );
        assert_eq!(read_cache(&file, "other"), None);
        std::fs::write(&file, r#"{"key":"k","index":null,"name":"","gpus":[]}"#).unwrap();
        assert_eq!(read_cache(&file, "k").map(|m| m.pick), Some(Pick::Cpu));
        // A list saved before the integrated flag is measured again.
        std::fs::write(
            &file,
            r#"{"key":"k","index":null,"name":"","gpus":[[0,"RX 570",8.0]]}"#,
        )
        .unwrap();
        assert_eq!(read_cache(&file, "k"), None);
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(read_cache(&file, "k"), None);
    }

    #[test]
    fn a_probe_line_without_a_gpu_ends_the_list() {
        let line = r#"{"cpu_ms":91.5,"gpu":"AMD Radeon Vega 8 Graphics (RADV RAVEN)","gpu_ms":7.25,"gpu_integrated":true}"#;
        let vega = Gpu {
            index: 0,
            name: "AMD Radeon Vega 8 Graphics (RADV RAVEN)".into(),
            integrated: true,
        };
        assert_eq!(
            parse_probe(line),
            Some(Probe {
                cpu_ms: Some(91.5),
                gpu: Some((vega, 7.25))
            })
        );
        assert_eq!(
            display_name("AMD Radeon RX 570 Series (RADV POLARIS10)"),
            "AMD Radeon RX 570 Series"
        );
        assert_eq!(
            parse_probe(r#"{"cpu_ms":91.5,"gpu":null,"gpu_ms":null}"#),
            Some(Probe {
                cpu_ms: Some(91.5),
                gpu: None
            })
        );
        assert_eq!(parse_probe("garbage"), None);
    }

    #[test]
    fn the_device_name_keeps_only_the_model() {
        assert_eq!(
            short_name("AMD Radeon RX 570 Series (RADV POLARIS10)"),
            "RX 570"
        );
        assert_eq!(
            short_name("AMD Radeon Vega 8 Graphics (RADV RAVEN)"),
            "Vega 8"
        );
        assert_eq!(short_name("NVIDIA GeForce RTX 3060"), "RTX 3060");
        assert_eq!(short_name("Orin"), "Orin");
    }
}
