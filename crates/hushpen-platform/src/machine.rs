//! What kind of computer this is, in words that many computers share: the system and its major
//! version, the family of the chip, and the memory as a common size. Never a name or a number
//! of this one computer.

/// The sizes computers are sold with, in GB.
const MEMORY_SIZES: [u64; 15] = [4, 8, 12, 16, 18, 24, 32, 36, 48, 64, 96, 128, 192, 256, 512];

/// "macOS 27", "Windows 11", or "Ubuntu 26".
pub fn system() -> String {
    #[cfg(target_os = "macos")]
    {
        let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
        format!("macOS {}", version.majorVersion)
    }
    #[cfg(target_os = "windows")]
    {
        // Windows 11 still calls itself version 10; only the build number tells.
        let build = windows::text(
            ::windows::core::w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            ::windows::core::w!("CurrentBuildNumber"),
        )
        .and_then(|build| build.parse::<u32>().ok());
        match build {
            Some(22_000..) => "Windows 11".to_owned(),
            Some(_) => "Windows 10".to_owned(),
            None => "Windows".to_owned(),
        }
    }
    #[cfg(target_os = "linux")]
    {
        linux_name(&std::fs::read_to_string("/etc/os-release").unwrap_or_default())
    }
}

/// The major version of macOS on a Mac with Apple silicon, and `None` on every other computer.
pub fn apple_silicon_macos() -> Option<isize> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    return Some(
        objc2_foundation::NSProcessInfo::processInfo()
            .operatingSystemVersion()
            .majorVersion,
    );
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    None
}

/// "Apple M4 Pro", "AMD Ryzen 7", or "Intel Core i7".
pub fn chip() -> Option<String> {
    #[cfg(target_os = "macos")]
    let name = macos_chip();
    #[cfg(target_os = "windows")]
    let name = windows::text(
        ::windows::core::w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"),
        ::windows::core::w!("ProcessorNameString"),
    );
    #[cfg(target_os = "linux")]
    let name = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|text| {
            let line = text.lines().find(|line| line.starts_with("model name"))?;
            Some(line.split_once(':')?.1.to_owned())
        });
    chip_family(&name?)
}

/// The memory of this computer as the nearest size computers are sold with, in GB.
pub fn memory_gb() -> Option<u64> {
    crate::memory::total_ram_bytes().map(common_size)
}

fn common_size(bytes: u64) -> u64 {
    let distance = |gb: u64| (gb << 30).abs_diff(bytes);
    MEMORY_SIZES
        .into_iter()
        .min_by_key(|&gb| distance(gb))
        .unwrap_or_default()
}

/// The family of a processor name. A name of another maker is left out: it may say anything.
fn chip_family(name: &str) -> Option<String> {
    let name = name.replace("(R)", "").replace("(TM)", "");
    let words: Vec<&str> = name.split_whitespace().collect();
    let digit = |word: &str| word.starts_with(|ch: char| ch.is_ascii_digit());
    let kept = match words.as_slice() {
        ["Apple", chip, rest @ ..] => {
            let mut kept = vec!["Apple", *chip];
            kept.extend(
                rest.first()
                    .filter(|word| ["Pro", "Max", "Ultra"].contains(word)),
            );
            kept
        }
        ["AMD", line, rest @ ..] => {
            let mut kept = vec!["AMD", *line];
            // "Ryzen 7 5800X" and "Ryzen AI 9 HX 370": up to the class, without the model.
            for word in rest.iter().take(2) {
                match *word {
                    "AI" => kept.push("AI"),
                    word if digit(word) && word.len() == 1 => {
                        kept.push(word);
                        break;
                    }
                    _ => break,
                }
            }
            kept
        }
        words => {
            let at = words.iter().position(|word| *word == "Intel")?;
            match &words[at + 1..] {
                ["Core", "Ultra", class, ..] if digit(class) => {
                    vec!["Intel", "Core", "Ultra", *class]
                }
                ["Core", class, ..] => {
                    let class = class.split('-').next().unwrap_or_default();
                    if ["i3", "i5", "i7", "i9"].contains(&class) {
                        vec!["Intel", "Core", class]
                    } else {
                        vec!["Intel", "Core"]
                    }
                }
                _ => vec!["Intel"],
            }
        }
    };
    Some(kept.join(" "))
}

#[cfg(any(target_os = "linux", test))]
fn linux_name(release: &str) -> String {
    let field = |key: &str| {
        release
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(|value| value.trim_matches('"').to_owned())
            .filter(|value| !value.is_empty())
    };
    let Some(name) = field("NAME") else {
        return "Linux".to_owned();
    };
    match field("VERSION_ID") {
        Some(version) => {
            let major = version.split('.').next().unwrap_or_default().to_owned();
            format!("{name} {major}")
        }
        None => name,
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn macos_chip() -> Option<String> {
    let mut name = [0_u8; 128];
    let mut size = name.len();
    // SAFETY: the name is terminated, and `size` holds the length of the buffer.
    let found = unsafe {
        libc::sysctlbyname(
            c"machdep.cpu.brand_string".as_ptr(),
            name.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if found != 0 {
        return None;
    }
    let text = std::ffi::CStr::from_bytes_until_nul(&name).ok()?;
    text.to_str().ok().map(str::to_owned)
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod windows {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::PCWSTR;

    /// A text value of the machine part of the registry.
    pub fn text(key: PCWSTR, value: PCWSTR) -> Option<String> {
        let mut buffer = [0_u16; 128];
        let mut bytes = size_of_val(&buffer) as u32;
        // SAFETY: the names are terminated; the writable buffer holds `bytes` bytes.
        let result = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key,
                value,
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if result.is_err() {
            return None;
        }
        let end = buffer.iter().position(|ch| *ch == 0)?;
        String::from_utf16(&buffer[..end]).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chip_is_named_by_its_family_only() {
        for (name, family) in [
            ("Apple M4", Some("Apple M4")),
            ("Apple M4 Pro", Some("Apple M4 Pro")),
            ("AMD Ryzen 7 5800X 8-Core Processor", Some("AMD Ryzen 7")),
            (
                "AMD Ryzen AI 9 HX 370 w/ Radeon 890M",
                Some("AMD Ryzen AI 9"),
            ),
            ("AMD EPYC 7763 64-Core Processor", Some("AMD EPYC")),
            (
                "Intel(R) Core(TM) i7-1185G7 @ 3.00GHz",
                Some("Intel Core i7"),
            ),
            (
                "12th Gen Intel(R) Core(TM) i5-12600K",
                Some("Intel Core i5"),
            ),
            ("Intel(R) Core(TM) Ultra 7 155H", Some("Intel Core Ultra 7")),
            ("Intel(R) Xeon(R) CPU E5-2680 v4", Some("Intel")),
            ("the workstation of someone", None),
        ] {
            assert_eq!(chip_family(name).as_deref(), family, "{name}");
        }
    }

    #[test]
    fn memory_is_a_common_size() {
        let gb = 1_u64 << 30;
        assert_eq!(common_size(16 * gb), 16);
        assert_eq!(common_size(gb * 157 / 10), 16);
        assert_eq!(common_size(37 * gb), 36);
        assert_eq!(common_size(2_000 * gb), 512);
    }

    #[test]
    fn a_linux_release_keeps_its_name_and_major_version() {
        let release = "PRETTY_NAME=\"Ubuntu 26.04.1 LTS\"\nNAME=\"Ubuntu\"\nVERSION_ID=\"26.04\"\n";
        assert_eq!(linux_name(release), "Ubuntu 26");
        assert_eq!(linux_name("NAME=\"Arch Linux\"\n"), "Arch Linux");
        assert_eq!(linux_name(""), "Linux");
    }

    #[test]
    fn this_computer_has_a_system_name() {
        assert!(!system().is_empty());
        assert!(memory_gb().is_none_or(|gb| MEMORY_SIZES.contains(&gb)));
    }
}
