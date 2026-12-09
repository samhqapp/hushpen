//! `cargo xtask symbols --out <file> [--binary <path>]`: the IndieCrumb symbol table of the macOS app.
//!
//! Input: the dSYM that `package` keeps at `target/release/hushpen.dSYM` (or any Mach-O with a
//! symbol table). Output: `{debug_id, image, symbols: [{addr, name}]}`, where `debug_id` is the
//! binary's UUID (crash frames carry it) and `addr` the offset from the load address. The release
//! workflow posts it to `https://crumb.samhq.app/ic/v1/symbols`, so crash stacks show function names.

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
    let binary = match binary {
        Some(binary) => binary,
        None => dsym_dwarf(&crate::package::target_dir(root).join("release/hushpen.dSYM"))?,
    };
    let uuid = output(Command::new("dwarfdump").arg("--uuid").arg(&binary))?;
    let nm = output(
        Command::new("nm")
            .args(["-n", "--defined-only"])
            .arg(&binary),
    )?;
    let json = table(&debug_id(&uuid)?, &nm)?;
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

/// The table JSON from `nm -n --defined-only`: code symbols only (`t`, `T`), addresses made relative
/// to `__mh_execute_header`, Rust names demangled without the hash.
fn table(debug_id: &str, nm: &str) -> Result<String, String> {
    let mut base = None;
    let mut symbols: Vec<(u64, String)> = Vec::new();
    for line in nm.lines() {
        let mut parts = line.split_whitespace();
        let (Some(addr), Some(kind), Some(raw)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(addr) = u64::from_str_radix(addr, 16) else {
            continue;
        };
        if raw == "__mh_execute_header" {
            base = Some(addr);
            continue;
        }
        if kind != "t" && kind != "T" {
            continue;
        }
        // Mach-O puts `_` before every C-level name; Rust's are `__R...` or `__ZN...`.
        let raw = raw.strip_prefix('_').unwrap_or(raw);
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
        let json: serde_json::Value = serde_json::from_str(&table("ABCD", nm).unwrap()).unwrap();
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
        assert!(table("ABCD", "0000000100006b24 T _main\n").is_err());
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
