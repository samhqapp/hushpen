//! `cargo xtask symbols --out <file> [--binary <path>]`: the IndieCrumb symbol table of the app.
//!
//! Input: macOS, the dSYM that `package` keeps at `target/release/hushpen.dSYM`; Linux, the
//! unstripped `target/release/hushpen.debug` it keeps (or any Mach-O or ELF with a symbol table).
//! Output: `{debug_id, image, symbols: [{addr, name}]}`, where `debug_id` is the id crash frames carry
//! (the Mach-O UUID, or the GNU build id in IndieCrumb's form) and `addr` the offset from the load
//! address. The release workflow posts it to `https://crumb.samhq.app/ic/v1/symbols`, so crash stacks
//! show function names.
// shortcut: no Windows table. The release profile's `strip = "symbols"` links hushpen.exe with
// /DEBUG:NONE, so it has no PDB GUID (frames send no debug_id) and no PDB to read. When Windows crash
// reports need names: link hushpen-app with /DEBUG (strip "none" for that package, as on Linux) and
// add a PDB reader here (llvm-pdbutil or the `pdb` crate).

use std::path::{Path, PathBuf};
use std::process::Command;

// The server's limits for one table.
const MAX_SYMBOLS: usize = 200_000;
const MAX_BYTES: usize = 10 << 20;
const MAX_NAME: usize = 256;

pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let mut out = None;
    let mut binary = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = PathBuf::from(args.next().ok_or(format!("{arg} needs a value"))?);
        match arg.as_str() {
            "--out" => out = Some(value),
            "--binary" => binary = Some(value),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let out = out.ok_or("--out <file> is required")?;
    let release = crate::package::target_dir(root).join("release");
    let binary = match binary {
        Some(binary) => binary,
        None if cfg!(target_os = "linux") => release.join("hushpen.debug"),
        None => dsym_dwarf(&release.join("hushpen.dSYM"))?,
    };
    let head = std::fs::read(&binary)
        .map_err(|e| format!("cannot read {}: {e}", binary.display()))?;
    let elf = head.starts_with(b"\x7fELF");
    let id = if elf {
        // Offsets in crash frames start at the first segment, at address 0 only in a PIE.
        if head.get(16) != Some(&3) {
            return Err(format!("{} is not a PIE (ET_DYN)", binary.display()));
        }
        build_id(&output(Command::new("readelf").arg("-n").arg(&binary))?)?
    } else {
        debug_id(&output(Command::new("dwarfdump").arg("--uuid").arg(&binary))?)?
    };
    let nm = output(
        Command::new("nm")
            .args(["-n", "--defined-only"])
            .arg(&binary),
    )?;
    let json = table(&id, &nm, !elf)?;
    std::fs::write(&out, &json).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    println!("symbols: {} ({} bytes)", out.display(), json.len());
    Ok(())
}

/// The one DWARF file inside a dSYM bundle (its name carries cargo's hash).
fn dsym_dwarf(dsym: &Path) -> Result<PathBuf, String> {
    let dir = dsym.join("Contents/Resources/DWARF");
    let mut files = std::fs::read_dir(&dir)
        .map_err(|e| {
            format!(
                "no dSYM at {}: {e} (build with `cargo xtask package` on macOS)",
                dsym.display()
            )
        })?
        .filter_map(|entry| entry.ok().map(|e| e.path()));
    match (files.next(), files.next()) {
        (Some(file), None) => Ok(file),
        _ => Err(format!("expected one file in {}", dir.display())),
    }
}

fn output(command: &mut Command) -> Result<String, String> {
    let out = command
        .output()
        .map_err(|e| format!("cannot run {command:?}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{command:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    String::from_utf8(out.stdout).map_err(|_| format!("{command:?} printed non-UTF-8"))
}

/// `UUID: E96A6717-B8CC-3164-A672-2FBD378C8293 (arm64) <path>`, exactly one architecture.
fn debug_id(dwarfdump: &str) -> Result<String, String> {
    let ids: Vec<&str> = dwarfdump
        .lines()
        .filter_map(|line| line.strip_prefix("UUID: ")?.split_whitespace().next())
        .collect();
    match ids.as_slice() {
        [id] if id.len() == 36 => Ok(id.to_ascii_uppercase()),
        _ => Err(format!("expected one UUID, dwarfdump printed: {dwarfdump}")),
    }
}

/// `Build ID: <hex>` from `readelf -n`, as IndieCrumb's id: the first 16 bytes with the first three
/// fields byte-swapped (the Breakpad and Sentry rule, the same one the crate's crash frames use).
fn build_id(readelf: &str) -> Result<String, String> {
    let hex = readelf
        .lines()
        .find_map(|line| line.trim().strip_prefix("Build ID: "))
        .ok_or("readelf printed no Build ID; link with --build-id")?;
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16))
        .collect::<Result<_, _>>()
        .map_err(|_| format!("bad build id {hex}"))?;
    let mut g = [0u8; 16];
    let n = bytes.len().min(16);
    g[..n].copy_from_slice(&bytes[..n]);
    g[..4].reverse();
    g[4..6].reverse();
    g[6..8].reverse();
    let hex: String = g.iter().map(|b| format!("{b:02X}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// The table JSON from `nm -n --defined-only`: code symbols only (`t`, `T`), Rust names demangled
/// without the hash. Mach-O addresses are made relative to `__mh_execute_header`; a PIE ELF's are
/// already offsets from its load address.
fn table(debug_id: &str, nm: &str, macho: bool) -> Result<String, String> {
    let mut base = (!macho).then_some(0);
    let mut symbols: Vec<(u64, String)> = Vec::new();
    for line in nm.lines() {
        let mut parts = line.split_whitespace();
        let (Some(addr), Some(kind), Some(raw)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(addr) = u64::from_str_radix(addr, 16) else {
            continue;
        };
        if macho && raw == "__mh_execute_header" {
            base = Some(addr);
            continue;
        }
        if kind != "t" && kind != "T" {
            continue;
        }
        // Mach-O puts `_` before every C-level name; Rust's are `__R...` or `__ZN...`.
        let raw = if macho { raw.strip_prefix('_').unwrap_or(raw) } else { raw };
        let mut name = match rustc_demangle::try_demangle(raw) {
            Ok(name) => format!("{name:#}"),
            Err(_) => raw.to_owned(),
        };
        if let Some((cut, _)) = name.char_indices().nth(MAX_NAME) {
            name.truncate(cut);
        }
        // Neighbours with one name answer every lookup the same way, so one entry is enough.
        if symbols.last().is_none_or(|(_, last)| *last != name) {
            symbols.push((addr, name));
        }
    }
    let base = base.ok_or("nm listed no __mh_execute_header; is this a macOS executable?")?;
    if symbols.len() > MAX_SYMBOLS {
        return Err(format!(
            "{} symbols, the server takes at most {MAX_SYMBOLS}",
            symbols.len()
        ));
    }
    let list: Vec<_> = symbols
        .into_iter()
        .filter_map(|(addr, name)| {
            Some(serde_json::json!({"addr": addr.checked_sub(base)?, "name": name}))
        })
        .collect();
    let json =
        serde_json::json!({"debug_id": debug_id, "image": "hushpen", "symbols": list}).to_string();
    if json.len() > MAX_BYTES {
        return Err(format!(
            "symbol table is {} bytes, the server takes at most {MAX_BYTES}",
            json.len()
        ));
    }
    Ok(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_keeps_code_relative_to_the_header_and_demangles() {
        let nm = "\
0000000100000000 T __mh_execute_header
00000001000065a0 t __RNvCsaND5ic3APrw_5dsymt4main
0000000100006a28 t __ZN5dsymt4work17h0123456789abcdefE
0000000100006a40 t __ZN5dsymt4work17h0123456789abcdefE
0000000100006b24 T _main
0000000100008000 D _some_data
0000000100009000 S __some_section_symbol
";
        let json: serde_json::Value =
            serde_json::from_str(&table("ABCD", nm, true).unwrap()).unwrap();
        assert_eq!(json["debug_id"], "ABCD");
        assert_eq!(json["image"], "hushpen");
        assert_eq!(
            json["symbols"],
            serde_json::json!([
                {"addr": 0x65a0, "name": "dsymt::main"},
                {"addr": 0x6a28, "name": "dsymt::work"},
                {"addr": 0x6b24, "name": "main"},
            ])
        );
        assert!(table("ABCD", "0000000100006b24 T _main\n", true).is_err());
    }

    #[test]
    fn elf_table_keeps_addresses_and_names() {
        let nm = "\
0000000000047ac0 T _start
0000000000048000 t _ZN5dsymt4work17h0123456789abcdefE
0000000000110850 d some_data
";
        let json: serde_json::Value =
            serde_json::from_str(&table("ABCD", nm, false).unwrap()).unwrap();
        assert_eq!(
            json["symbols"],
            serde_json::json!([
                {"addr": 0x47ac0, "name": "_start"},
                {"addr": 0x48000, "name": "dsymt::work"},
            ])
        );
    }

    #[test]
    fn build_id_uses_the_breakpad_rule() {
        // Sentry's documented example; the indiecrumb crate turns the same bytes into the same id.
        let readelf = "  GNU                  0x00000014\tNT_GNU_BUILD_ID (unique build ID bitstring)\n    Build ID: b5381a457906d279073822a5ceb24c4bfef94ddb\n";
        assert_eq!(
            build_id(readelf).unwrap(),
            "451A38B5-0679-79D2-0738-22A5CEB24C4B"
        );
        assert!(build_id("no notes").is_err());
    }

    #[test]
    fn debug_id_needs_exactly_one_uuid() {
        let one = "UUID: e96a6717-b8cc-3164-a672-2fbd378c8293 (arm64) /x/hushpen\n";
        assert_eq!(
            debug_id(one).unwrap(),
            "E96A6717-B8CC-3164-A672-2FBD378C8293"
        );
        assert!(debug_id(&format!("{one}{}", one.replace("arm64", "x86_64"))).is_err());
        assert!(debug_id("").is_err());
    }
}
