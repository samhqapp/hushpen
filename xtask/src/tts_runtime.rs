//! `cargo xtask tts-runtime [--target <t>] [--dir <dir>]`: fetches the libraries that the
//! `hushpen-tts` worker opens at run time: sherpa-onnx and NeuTTS for the voices, and
//! transcribe.cpp for the speaker labels of a meeting.
//!
//! The worker builds without them and nothing downloads at build time. The release archives of
//! one pinned version are fetched here, each with its size and sha256, and every library taken
//! out of an archive is checked against its own pinned digest. `cargo xtask package` calls
//! [`ensure`] for its target, so a package can only ship the pinned files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::package::names::Target;
use crate::package::{copy, run_tool, sha256_hex};

/// The only sherpa-onnx release whose C API layout the worker knows (see its `sherpa` module).
pub const SHERPA_VERSION: &str = "2.0.0";
/// The ONNX Runtime library inside that release, which sherpa-onnx runs Kokoro on.
pub const ONNXRUNTIME_VERSION: &str = "1.28.2";
const RELEASE: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.0";

/// One library a package ships, with the digest of the exact file in the release archive.
pub struct Lib {
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

/// The transcribe.cpp release whose C API the worker knows (see its `diarize` module). Its
/// libraries keep the code for each processor apart; the Vulkan one is not shipped, and neither
/// is the cxx API library of sherpa-onnx, which nothing calls.
pub const TRANSCRIBE_VERSION: &str = "0.6.0";
const TRANSCRIBE_RELEASE: &str =
    "https://github.com/handy-computer/transcribe.cpp/releases/download/v0.6.0";

/// The NeuTTS release whose C API the worker knows (see its `neutts` module). Its maker publishes
/// the library for each desktop system in the Python packages of that release, which are zip
/// files. The rest of a package, the Python code, is not used.
pub const NEUTTS_VERSION: &str = "2.0.1";

/// A pinned release archive and the libraries the worker needs out of it.
pub struct Archive {
    pub target: Target,
    pub release: &'static str,
    pub file: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    /// Where the libraries are inside the archive.
    pub folder: &'static str,
    pub libs: &'static [Lib],
}

const fn lib(name: &'static str, bytes: u64, sha256: &'static str) -> Lib {
    Lib {
        name,
        bytes,
        sha256,
    }
}

const ARCHIVES: [Archive; 12] = [
    Archive {
        target: Target::MacosArm64,
        release: RELEASE,
        file: "sherpa-onnx-v2.0.0-osx-arm64-shared-lib.tar.bz2",
        bytes: 8_704_036,
        sha256: "a28dfdbf62677f712f29116271880a2552c09b6f06b485e6dad64ea56ad9fffe",
        folder: "sherpa-onnx-v2.0.0-osx-arm64-shared-lib/lib",
        libs: &[
            lib(
                "libsherpa-onnx-c-api.dylib",
                4_095_008,
                "2d4ff0698773133858aabc7aa6c396b6243db8385bb6da8f965ae235311f0d61",
            ),
            Lib {
                name: "libonnxruntime.dylib",
                bytes: 28_775_120,
                sha256: "3567d114f7299d559993e536d605a6f46d7bc9d2542004accc80ee9bf5457f0b",
            },
        ],
    },
    Archive {
        target: Target::LinuxX64,
        release: RELEASE,
        file: "sherpa-onnx-v2.0.0-linux-x64-shared-lib.tar.bz2",
        bytes: 9_690_703,
        sha256: "e95f0bb7dbf838d45b0c2831be780b5236fa4c2f891e8bc95b1859dd3311d392",
        folder: "sherpa-onnx-v2.0.0-linux-x64-shared-lib/lib",
        libs: &[
            lib(
                "libsherpa-onnx-c-api.so",
                4_838_888,
                "c942b1b81a66ab9f247d8f28aac7dd373f81063f008b880136d32d011fa87f4e",
            ),
            Lib {
                name: "libonnxruntime.so",
                bytes: 27_026_609,
                sha256: "4b3607aebd1784b26b6f9b20e4bd974c7ab8287043e4d095cb7d2cb40b5e566e",
            },
        ],
    },
    Archive {
        target: Target::LinuxArm64,
        release: RELEASE,
        file: "sherpa-onnx-v2.0.0-linux-aarch64-shared-cpu-lib.tar.bz2",
        bytes: 12_468_072,
        sha256: "833848c29192f137ced0cd9670699e5ad5ad524dead39baa4925c0e1d52275d0",
        folder: "sherpa-onnx-v2.0.0-linux-aarch64-shared-cpu-lib/lib",
        libs: &[
            lib(
                "libsherpa-onnx-c-api.so",
                4_374_312,
                "323ca4e8094b569b4666c85774e306ba4b973312154ae207f0f04dff4768a178",
            ),
            Lib {
                name: "libonnxruntime.so",
                bytes: 34_606_912,
                sha256: "cfc800d4438f15e8d9017521326776ca7117d8783cb847ccccc2fc61ac4d540f",
            },
        ],
    },
    Archive {
        target: Target::WindowsX64,
        release: RELEASE,
        file: "sherpa-onnx-v2.0.0-win-x64-shared-MT-Release-lib.tar.bz2",
        bytes: 7_878_613,
        sha256: "7a83c48e6c07754028d99e8304da42e184b12223b9a4d15d0e0fd4b707d1cff5",
        folder: "sherpa-onnx-v2.0.0-win-x64-shared-MT-Release-lib/lib",
        libs: &[
            lib(
                "sherpa-onnx-c-api.dll",
                4_249_088,
                "9b6dc14bfab0378fc4569d6b9785cd06036d36efd3a90f0842e42b9e12f0b1ce",
            ),
            lib(
                "onnxruntime.dll",
                17_799_168,
                "7f66f939a881baf4f46a2216496798edf4a1429878b646d12674aa62f27d8a25",
            ),
            lib(
                "onnxruntime_providers_shared.dll",
                104_960,
                "551d0e1fe4c227d8542314ba718d52f4379e0c7bfe729a37c59833a884e27b4d",
            ),
        ],
    },
    Archive {
        target: Target::MacosArm64,
        release: TRANSCRIBE_RELEASE,
        file: "transcribe-native-0.6.0-macos-arm64-metal.tar.gz",
        bytes: 2_823_711,
        sha256: "fd0449374270bf29e38669dbb503d9ab646b0ee6f04a6fff208f2e76c41bde2a",
        folder: "transcribe-native-macos-arm64-metal",
        libs: &[
            lib(
                "libtranscribe.dylib",
                2_131_104,
                "210a84a56b5541a6c7180cd644c97ff0366ed563ec0b1f6f47fe1287e497bea3",
            ),
            lib(
                "libggml.dylib",
                72_976,
                "9c8788ee3bf70bce6fcdaac3f7857a21ceb51a75cf7f96bef005d9efc31327e2",
            ),
            lib(
                "libggml-base.dylib",
                691_520,
                "4ddd148cde174dd8f40c326ec81e1e372acdf719f05a933d7e61b4bc5f0a727c",
            ),
            lib(
                "libggml-cpu.dylib",
                934_816,
                "de4e9eeb20f2fba16342332fd962edab619e2569e08ab242a194f133f3ef4ddd",
            ),
            lib(
                "libggml-metal.dylib",
                6_040_848,
                "cd8fb672ad573d4f51e7cf026c6ec6529ae08a22e6c4393fbcd7c74b26f8445e",
            ),
        ],
    },
    Archive {
        target: Target::LinuxX64,
        release: TRANSCRIBE_RELEASE,
        file: "transcribe-native-0.6.0-linux-x86_64-cpu-vulkan.tar.gz",
        bytes: 22_614_272,
        sha256: "6c5825c73f98f7413c66450fabb31e9c3213434f9491356aa78e09ea8964da6d",
        folder: "transcribe-native-linux-x86_64-cpu-vulkan",
        libs: &[
            lib(
                "libtranscribe.so",
                3_130_856,
                "3db83a5f0e13455a3523d21933c985b3d6b4984ec4def9f2f8138d4620ffbfcf",
            ),
            lib(
                "libggml.so",
                220_776,
                "33d3f90688fc5438b54c9e8068725879eb6a4fd0617d845e601b6f4524f79536",
            ),
            lib(
                "libggml-base.so",
                857_936,
                "7869e9bb3f918e543228b3b192ac228e4a02dd41f31a84a9abd9d8b3cd97930e",
            ),
            lib(
                "libggml-cpu-alderlake.so",
                1_335_368,
                "d44678a4d2b8ecdd2cdb21219fa74bae9da33da0a0558bede2911ed6864a3db3",
            ),
            lib(
                "libggml-cpu-cannonlake.so",
                1_523_784,
                "b7d2fd4e7a0c41b9875ebc5d7019b06c1d76032e35084deef4832e1f03c833f6",
            ),
            lib(
                "libggml-cpu-cascadelake.so",
                1_536_072,
                "836d8d74d354dccfaaa7e76a1cc8a6bc78cfa5ca914c2a31f77ad64b3a8a2fd1",
            ),
            lib(
                "libggml-cpu-cooperlake.so",
                1_536_072,
                "eb3a3688b4da149bbb68f38da0790efeb1b7bd9cbf73bbb237f11762a483fe23",
            ),
            lib(
                "libggml-cpu-haswell.so",
                1_335_368,
                "a0733a2a7fc2921bb93c24f241cf1dab26bcef7b50b83e322ede751d3ff5ad10",
            ),
            lib(
                "libggml-cpu-icelake.so",
                1_536_072,
                "fda61b36a7e3b061fa64e0cf32b65bc1b0b3e915dcfe3705111d2d4f9e3193d8",
            ),
            lib(
                "libggml-cpu-ivybridge.so",
                1_265_736,
                "e668bcb790574ceb819e70e8e200a7022c3ab34eb7bbdeef29532ffbfbbed48a",
            ),
            lib(
                "libggml-cpu-piledriver.so",
                1_261_640,
                "54b06c91eb8b915b28bb4d8502647db48ba70dad85d1425c15c57f0fa9f749ab",
            ),
            lib(
                "libggml-cpu-sandybridge.so",
                1_249_352,
                "5c5a4fcba5c2635ff22d99022e5b62862142b320621b179cf33d235f2b6e62c3",
            ),
            lib(
                "libggml-cpu-sapphirerapids.so",
                1_818_920,
                "37604fb8df5b50751f99b09d23549cfe77efc512527d3bf7eb3ff07465db6f06",
            ),
            lib(
                "libggml-cpu-skylakex.so",
                1_527_880,
                "d0c9e442ff57eeb61e753fa990a4e21f053b744817cd76be8396d3b9eb6f67a4",
            ),
            lib(
                "libggml-cpu-sse42.so",
                946_248,
                "6bece7bd519ddc86a792867badd23737435485cbf28a5e8dcbfcfd737ac50f1c",
            ),
            lib(
                "libggml-cpu-x64.so",
                921_672,
                "bb0b773429822a14d9dfc4c522a2aadbb2e3990dbcc6cd2c241612331a2bcb53",
            ),
            lib(
                "libggml-cpu-zen4.so",
                1_536_072,
                "a641dcbdfcee68ff9538869f88e6277ce06bafff581196c2ae9a5f66a8859157",
            ),
        ],
    },
    Archive {
        target: Target::LinuxArm64,
        release: TRANSCRIBE_RELEASE,
        file: "transcribe-native-0.6.0-linux-aarch64-cpu-vulkan.tar.gz",
        bytes: 18_271_700,
        sha256: "22f68478b923c78cb3a9bd2e7a014dc3f978397db81cffc379d47c53299184f4",
        folder: "transcribe-native-linux-aarch64-cpu-vulkan",
        libs: &[
            lib(
                "libtranscribe.so",
                2_627_120,
                "4a1bcb4ccebdf974f2eabb4c506d6b644bd0c107bb8fbe1e9ae27f57144dc157",
            ),
            lib(
                "libggml.so",
                266_024,
                "0fc2eee5d550965d0cdb5cb22c1654b03da6dadb9abb5848a1c00c8a9174eabf",
            ),
            lib(
                "libggml-base.so",
                857_944,
                "9917647b0307f2d2a0754cf045480fd375db7a55033cbaa2518fd8d30a01f94b",
            ),
            lib(
                "libggml-cpu-armv8.0_1.so",
                987_216,
                "d8006e001a85437e2aacaa132fa1fbe7fe5d593d5fce9be9adf5bc4317108ed0",
            ),
            lib(
                "libggml-cpu-armv8.2_1.so",
                987_200,
                "cd8028167818e07f7339207411b7519eb869dc7353f655c5864085505daeb184",
            ),
            lib(
                "libggml-cpu-armv8.2_2.so",
                987_200,
                "289a2433382a947b81c0d410cd91dfe903a2ba7ddfc5987621faa6f57199e4e8",
            ),
            lib(
                "libggml-cpu-armv8.2_3.so",
                987_192,
                "05fc01039ccb73cbea9f040b6868a9ef2bac05d9ee810ba711a7e3e4ae67cf1b",
            ),
            lib(
                "libggml-cpu-armv8.6_1.so",
                987_192,
                "671a3ef2a088d3595f78ba2c5629fab30052bc84f6d8b1bdb1f09fc4db0e1236",
            ),
            lib(
                "libggml-cpu-armv8.6_2.so",
                987_192,
                "0c381e7fef95133349c928f1b22efe5915a9ce168f3fbfcba0e68f161252c65e",
            ),
            lib(
                "libggml-cpu-armv9.2_1.so",
                1_052_728,
                "95efd3d79dcfb32fb585788a48948c30afa094386fa4a32a180aac55d7e26cd7",
            ),
            lib(
                "libggml-cpu-armv9.2_2.so",
                1_052_728,
                "6669af0a3150e8bc87336bdbf5768fdd1e21e40bcd70ed0798fd21f14e6e9096",
            ),
        ],
    },
    Archive {
        target: Target::WindowsX64,
        release: TRANSCRIBE_RELEASE,
        file: "transcribe-native-0.6.0-windows-x86_64-cpu-vulkan.tar.gz",
        bytes: 18_044_508,
        sha256: "d30604227513b5b6545544940806379b5d4e2349efd47265d4db6611cdab453f",
        folder: "transcribe-native-windows-x86_64-cpu-vulkan",
        libs: &[
            lib(
                "transcribe.dll",
                2_636_288,
                "5b6e946a852b995b1e2454c105bc418a5af30628e203d83e57ab4e6a55b852e7",
            ),
            lib(
                "ggml.dll",
                61_440,
                "c2e0953c4ec01f71a0dfb991382d8c2d240a63ade24ec390d36dfb3319fe495a",
            ),
            lib(
                "ggml-base.dll",
                712_192,
                "1b654f23ed4e0a931966564eae842cbc592baa99ff186abf3c1f79faa472ba9c",
            ),
            lib(
                "ggml-cpu-alderlake.dll",
                1_114_624,
                "7f403f19221aec401ac729d56b92a2e81ed349dc5cd85e155dd07b1fe5f7f269",
            ),
            lib(
                "ggml-cpu-cannonlake.dll",
                1_232_896,
                "9213efa90456d00d7b638a19809ced43f1a0b3e2de76170a7483336e925e18d5",
            ),
            lib(
                "ggml-cpu-cascadelake.dll",
                1_235_456,
                "fe92aafc4d3070afcb7e3880fafa746e8e2bbd309daddf27ae35e379b3feefc1",
            ),
            lib(
                "ggml-cpu-haswell.dll",
                1_116_160,
                "45b56ae5547a86bb27ac4298fae6cb1a9444be6975fe99198192636b0ecd201e",
            ),
            lib(
                "ggml-cpu-icelake.dll",
                1_235_456,
                "1c085e030e136b525521b595f98219a2704f9e93526b67de673016e2d40ae3ba",
            ),
            lib(
                "ggml-cpu-sandybridge.dll",
                1_094_144,
                "5e9f9f9245db70a63aaf5fdfa7459ea66d46f7bb23083b871484e2fcdbe15858",
            ),
            lib(
                "ggml-cpu-skylakex.dll",
                1_232_896,
                "f3742dd33d3546df7d54bf19202190dbf38d8269646bc0e840d7b655f5781cf8",
            ),
            lib(
                "ggml-cpu-sse42.dll",
                861_184,
                "db4ff45b3fd9fa8b8f371760cdb98aed53a3141c77e7b53b1938239979061a81",
            ),
            lib(
                "ggml-cpu-x64.dll",
                862_208,
                "c636957d6b10291e8af897e33328534d5ae39fef4abbf5629da22143aa8de3eb",
            ),
        ],
    },
    Archive {
        target: Target::MacosArm64,
        release: "https://files.pythonhosted.org/packages/a0/8b/190ba35689ca06a38648db4191c75497f50a3190ad6f1d6e7e1b7c8e40f0",
        file: "neutts-2.0.1-py3-none-macosx_11_0_arm64.whl",
        bytes: 9_989_854,
        sha256: "70d7bbab02e3ddc6d646acc1afeb31b5015ab15a8fbcc936f87f1574d814b8dc",
        folder: "neutts",
        libs: &[lib(
            "libneutts.dylib",
            7_761_216,
            "fd627b9e128b83179b46cfc10f7a8034b6cce1f478c421cbd4494f4e867286a7",
        )],
    },
    Archive {
        target: Target::LinuxX64,
        release: "https://files.pythonhosted.org/packages/1a/12/829998f8c98b59d02ef16d8d37abf54298c004bf969e349a823a224c41ff",
        file: "neutts-2.0.1-py3-none-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
        bytes: 11_192_565,
        sha256: "fcd679b7a0c96fd3c76f417a00dfbf998758d9ea111354b85f90563f12f3c3d9",
        folder: "neutts",
        libs: &[lib(
            "libneutts.so",
            10_885_464,
            "77d0268cf751a00cf4612d51ce73e49caa051aae1966e59ebb1c1919602628a9",
        )],
    },
    Archive {
        target: Target::LinuxArm64,
        release: "https://files.pythonhosted.org/packages/8b/d8/4aa650addd3a9dd88bc37ac219073641a58855db69f19ce49734ac17bf4a",
        file: "neutts-2.0.1-py3-none-manylinux_2_27_aarch64.manylinux_2_28_aarch64.whl",
        bytes: 10_882_777,
        sha256: "0342b5bb11134322873d29cf8ab0f118139b65dd06a362fc28c40d9a77aa3dc7",
        folder: "neutts",
        libs: &[lib(
            "libneutts.so",
            9_780_824,
            "8d4df9ff200fb84d7482dba89400afd357f92ae13c08f66d99aa6caa479883c9",
        )],
    },
    Archive {
        target: Target::WindowsX64,
        release: "https://files.pythonhosted.org/packages/ab/93/a9ae0dc467f7ed2c48e56345baae5c0401154996defda403fae23230592a",
        file: "neutts-2.0.1-py3-none-win_amd64.whl",
        bytes: 10_689_759,
        sha256: "32365bbc0da068cff984c03591e3e5c38aeb89910306ea00002c4676917115b9",
        folder: "neutts",
        libs: &[lib(
            "neutts.dll",
            10_979_840,
            "33a324e76351ba5c9cb02845c2e643258ffbb0b50cb2caed4291dc997ed0d7bd",
        )],
    },
];

fn archives(target: Target) -> impl Iterator<Item = &'static Archive> {
    ARCHIVES
        .iter()
        .filter(move |archive| archive.target == target)
}

/// Every library a package of `target` ships for the worker.
pub fn libs(target: Target) -> impl Iterator<Item = &'static Lib> {
    archives(target).flat_map(|archive| archive.libs)
}

/// The folder the packaging step reads the libraries of `target` from.
pub fn dir(target_dir: &Path, target: Target) -> PathBuf {
    target_dir.join("tts-runtime").join(target.name())
}

/// The library files of one target inside `dir`.
pub fn libs_in(dir: &Path, target: Target) -> Vec<PathBuf> {
    libs(target).map(|lib| dir.join(lib.name)).collect()
}

/// The file at `path` is the pinned library: right size, right sha256.
pub fn matches_pinned(path: &Path, lib: &Lib) -> Result<bool, String> {
    if !path.is_file() {
        return Ok(false);
    }
    let size = fs::metadata(path)
        .map_err(|e| format!("cannot stat {}: {e}", path.display()))?
        .len();
    Ok(size == lib.bytes && sha256_hex(path)? == lib.sha256)
}

/// The machine code of a library: the ELF `.text` section or the Mach-O `__TEXT,__text`
/// section of a 64-bit little-endian file. Packagers change the rest: the macOS bundle signs
/// every dylib again, and the AppImage tool strips each `.so` and sets its rpath.
pub fn code_section(bytes: &[u8]) -> Option<&[u8]> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let u64_at = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    let slice = |offset: u64, size: u64| {
        let start = usize::try_from(offset).ok()?;
        bytes.get(start..start.checked_add(usize::try_from(size).ok()?)?)
    };
    if bytes.starts_with(b"\x7fELF") {
        if bytes.get(4..6)? != [2, 1] {
            return None;
        }
        let headers = usize::try_from(u64_at(0x28)?).ok()?;
        let entry = usize::from(u16_at(0x3A)?);
        let count = usize::from(u16_at(0x3C)?);
        let names_at = headers + usize::from(u16_at(0x3E)?) * entry;
        let names = usize::try_from(u64_at(names_at + 0x18)?).ok()?;
        return (0..count).find_map(|index| {
            let header = headers + index * entry;
            let name = names + usize::try_from(u32_at(header)?).ok()?;
            (bytes.get(name..name + 6)? == b".text\0")
                .then(|| slice(u64_at(header + 0x18)?, u64_at(header + 0x20)?))
                .flatten()
        });
    }
    const MACH_O_64: u32 = 0xfeed_facf;
    const LC_SEGMENT_64: u32 = 0x19;
    if u32_at(0)? != MACH_O_64 {
        return None;
    }
    let field = |at: usize, name: &[u8]| {
        let raw = bytes.get(at..at + 16)?;
        Some(raw.split(|&byte| byte == 0).next()? == name)
    };
    let mut command = 32;
    for _ in 0..u32_at(16)? {
        let size = usize::try_from(u32_at(command + 4)?).ok()?;
        if u32_at(command)? == LC_SEGMENT_64 && field(command + 8, b"__TEXT")? {
            for section in 0..usize::try_from(u32_at(command + 64)?).ok()? {
                let at = command + 72 + section * 80;
                if field(at, b"__text")? {
                    return slice(u64::from(u32_at(at + 48)?), u64_at(at + 40)?);
                }
            }
        }
        command += size;
    }
    None
}

/// The library at `packaged` carries the same machine code as the pinned copy at `pinned`.
pub fn same_code(packaged: &Path, pinned: &Path) -> Result<bool, String> {
    if !packaged.is_file() {
        return Ok(false);
    }
    let read =
        |path: &Path| fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()));
    let (packaged, pinned_bytes) = (read(packaged)?, read(pinned)?);
    let pinned_code = code_section(&pinned_bytes)
        .ok_or_else(|| format!("{} has no code section", pinned.display()))?;
    Ok(code_section(&packaged) == Some(pinned_code))
}

/// Makes sure `dir` holds the pinned libraries of `target`, downloading an archive when one of
/// its libraries is missing or does not match. Returns `true` when a download ran.
pub fn ensure(dir: &Path, target: Target) -> Result<bool, String> {
    let mut downloaded = false;
    for archive in archives(target) {
        let mut ready = true;
        for lib in archive.libs {
            if !matches_pinned(&dir.join(lib.name), lib)? {
                ready = false;
                break;
            }
        }
        if !ready {
            fetch(dir, archive)?;
            downloaded = true;
        }
    }
    Ok(downloaded)
}

fn fetch(dir: &Path, archive: &Archive) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let scratch = dir.join("download");
    if scratch.exists() {
        fs::remove_dir_all(&scratch)
            .map_err(|e| format!("cannot clear {}: {e}", scratch.display()))?;
    }
    fs::create_dir_all(&scratch)
        .map_err(|e| format!("cannot create {}: {e}", scratch.display()))?;
    let result = fetch_into(dir, &scratch, archive);
    let _ = fs::remove_dir_all(&scratch);
    result
}

fn fetch_into(dir: &Path, scratch: &Path, archive: &Archive) -> Result<(), String> {
    let package = scratch.join(archive.file);
    let url = format!("{}/{}", archive.release, archive.file);
    run_tool(
        Command::new("curl")
            .args(["-fsSL", "--retry", "3", "-o"])
            .arg(&package)
            .arg(&url),
        "curl a voice worker library",
    )?;
    let size = fs::metadata(&package)
        .map_err(|e| format!("cannot stat {}: {e}", package.display()))?
        .len();
    let hash = sha256_hex(&package)?;
    if size != archive.bytes || hash != archive.sha256 {
        return Err(format!(
            "{} is not the pinned archive (size {size}, sha256 {hash}); \
             expected {} bytes, {}",
            archive.file, archive.bytes, archive.sha256
        ));
    }
    if archive.file.ends_with(".whl") && std::env::consts::OS == "linux" {
        // GNU tar does not read zip files, as the tar of macOS and Windows does.
        run_tool(
            Command::new("python3")
                .args(["-I", "-m", "zipfile", "-e"])
                .arg(&package)
                .arg(scratch),
            "unpack a voice worker library with python3",
        )?;
    } else {
        // tar tells bzip2 from gzip by itself when it reads.
        run_tool(
            crate::package::archive_tool()?
                .arg("-xf")
                .arg(&package)
                .arg("-C")
                .arg(scratch),
            "tar -xf a voice worker library",
        )?;
    }
    for lib in archive.libs {
        let extracted = scratch.join(archive.folder).join(lib.name);
        let to = dir.join(lib.name);
        copy(&extracted, &to)?;
        if !matches_pinned(&to, lib)? {
            return Err(format!(
                "{} in {} is not the pinned library",
                lib.name, archive.file
            ));
        }
    }
    println!(
        "tts-runtime: {} for {} is in {}",
        archive.file,
        archive.target.name(),
        dir.display()
    );
    Ok(())
}

struct Options {
    target: Option<Target>,
    dir: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        target: None,
        dir: None,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| iter.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--target" => options.target = Some(Target::parse(value("--target")?)?),
            "--dir" => options.dir = Some(PathBuf::from(value("--dir")?)),
            other => return Err(format!("unknown tts-runtime argument {other:?}")),
        }
    }
    Ok(options)
}

pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let options = parse_args(args)?;
    let target = match options.target {
        Some(target) => target,
        None => Target::host()?,
    };
    let dir = options
        .dir
        .unwrap_or_else(|| dir(&crate::package::target_dir(root), target));
    ensure(&dir, target)?;
    for path in libs_in(&dir, target) {
        println!("{}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_target_has_its_runtime_libraries() {
        for (target, extension, voice, speakers) in [
            (Target::MacosArm64, ".dylib", "lib", "lib"),
            (Target::LinuxX64, ".so", "lib", "lib"),
            (Target::LinuxArm64, ".so", "lib", "lib"),
            (Target::WindowsX64, ".dll", "", ""),
        ] {
            assert_eq!(archives(target).count(), 3);
            assert!(archives(target).all(|archive| archive.sha256.len() == 64));
            let names: Vec<&str> = libs(target).map(|lib| lib.name).collect();
            for wanted in [
                format!("{voice}sherpa-onnx-c-api{extension}"),
                format!("{voice}onnxruntime{extension}"),
                format!("{voice}neutts{extension}"),
                format!("{speakers}transcribe{extension}"),
                format!("{speakers}ggml{extension}"),
                format!("{speakers}ggml-base{extension}"),
            ] {
                assert!(names.contains(&wanted.as_str()), "{target:?} {wanted}");
            }
            assert!(names.iter().any(|name| name.contains("ggml-cpu")));
            assert!(!names.iter().any(|name| name.contains("vulkan")));
            assert!(libs(target).all(|lib| lib.bytes > 0 && lib.sha256.len() == 64));
            // One folder holds them all, so no two may share a name.
            let mut distinct = names.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!(distinct.len(), names.len());
        }
    }

    #[test]
    fn the_folder_layout_groups_the_libraries_by_target() {
        let dir = dir(Path::new("/t"), Target::LinuxArm64);
        assert_eq!(dir, Path::new("/t/tts-runtime/linux-arm64"));
        let libs = libs_in(&dir, Target::LinuxArm64);
        assert_eq!(
            libs[..2],
            [
                dir.join("libsherpa-onnx-c-api.so"),
                dir.join("libonnxruntime.so")
            ]
        );
        assert!(libs.contains(&dir.join("libtranscribe.so")));
    }

    #[test]
    fn a_library_matches_only_its_pinned_digest() {
        let dir = std::env::temp_dir().join(format!("tts-rt-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let lib = Lib {
            name: "libx.so",
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        let path = dir.join("libx.so");
        assert!(!matches_pinned(&path, &lib).unwrap());
        fs::write(&path, b"abc").unwrap();
        assert!(matches_pinned(&path, &lib).unwrap());
        fs::write(&path, b"abcd").unwrap();
        assert!(!matches_pinned(&path, &lib).unwrap());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A 64-bit little-endian ELF file with a section-name table and `.text` holding `code`.
    fn elf(code: &[u8]) -> Vec<u8> {
        let names = b"\0.text\0.shstrtab\0";
        let names_at = 64u64;
        let code_at = names_at + names.len() as u64;
        let headers = code_at + code.len() as u64;
        let mut file = vec![0u8; 64];
        file[..6].copy_from_slice(b"\x7fELF\x02\x01");
        file[0x28..0x30].copy_from_slice(&headers.to_le_bytes());
        file[0x3A..0x3C].copy_from_slice(&64u16.to_le_bytes());
        file[0x3C..0x3E].copy_from_slice(&3u16.to_le_bytes());
        file[0x3E..0x40].copy_from_slice(&2u16.to_le_bytes());
        file.extend_from_slice(names);
        file.extend_from_slice(code);
        let section = |name: u32, offset: u64, size: u64| {
            let mut header = vec![0u8; 64];
            header[..4].copy_from_slice(&name.to_le_bytes());
            header[0x18..0x20].copy_from_slice(&offset.to_le_bytes());
            header[0x20..0x28].copy_from_slice(&size.to_le_bytes());
            header
        };
        file.extend(section(0, 0, 0));
        file.extend(section(1, code_at, code.len() as u64));
        file.extend(section(7, names_at, names.len() as u64));
        file
    }

    /// A 64-bit Mach-O file with one `__TEXT` segment whose `__text` section holds `code`.
    fn mach_o(code: &[u8], signature: &[u8]) -> Vec<u8> {
        let mut file = vec![0u8; 32];
        file[..4].copy_from_slice(&0xfeed_facfu32.to_le_bytes());
        file[16..20].copy_from_slice(&1u32.to_le_bytes());
        let mut segment = vec![0u8; 72 + 80];
        segment[..4].copy_from_slice(&0x19u32.to_le_bytes());
        segment[4..8].copy_from_slice(&(152u32).to_le_bytes());
        segment[8..14].copy_from_slice(b"__TEXT");
        segment[64..68].copy_from_slice(&1u32.to_le_bytes());
        segment[72..78].copy_from_slice(b"__text");
        segment[88..94].copy_from_slice(b"__TEXT");
        segment[112..120].copy_from_slice(&(code.len() as u64).to_le_bytes());
        segment[120..124].copy_from_slice(&(32u32 + 152).to_le_bytes());
        file.extend(segment);
        file.extend_from_slice(code);
        file.extend_from_slice(signature);
        file
    }

    #[test]
    fn the_code_section_survives_a_new_signature_or_a_strip() {
        assert_eq!(code_section(&elf(b"CODE")), Some(&b"CODE"[..]));
        let signed_once = mach_o(b"CODE", b"sig-1");
        let signed_again = mach_o(b"CODE", b"another-signature");
        assert_ne!(signed_once, signed_again);
        assert_eq!(code_section(&signed_once), code_section(&signed_again));
        assert_eq!(code_section(&signed_once), Some(&b"CODE"[..]));
        assert_ne!(code_section(&mach_o(b"EDOC", b"")), Some(&b"CODE"[..]));
        assert_eq!(code_section(b"not a library"), None);
        assert_eq!(code_section(&elf(b"CODE")[..80]), None);
    }

    #[test]
    fn arguments_are_parsed_and_unknown_ones_refused() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let options = parse_args(&args(&["--target", "linux-x64", "--dir", "/x"])).unwrap();
        assert_eq!(options.target, Some(Target::LinuxX64));
        assert_eq!(options.dir, Some(PathBuf::from("/x")));
        assert!(parse_args(&args(&["--dir"])).is_err());
        assert!(parse_args(&args(&["--bogus"])).is_err());
    }
}
