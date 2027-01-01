//! On Linux and Windows with Vulkan, the worker opens the Vulkan loader at run time (see vulkan_loader.c).

#[path = "nano/staging.rs"]
mod staging;

fn main() {
    if std::env::var("TARGET").as_deref() == Ok("aarch64-apple-darwin") {
        build_nano();
    }
    println!("cargo:rerun-if-changed=vulkan_loader.c");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if matches!(target.as_str(), "linux" | "windows")
        && std::env::var_os("CARGO_FEATURE_VULKAN").is_some()
    {
        // Whole archive: the symbol must win over the Vulkan library, which is then not linked.
        cc::Build::new()
            .file("vulkan_loader.c")
            .cargo_metadata(false)
            .compile("hushpen_vulkan_loader");
        let out = std::env::var("OUT_DIR").expect("OUT_DIR");
        println!("cargo:rustc-link-search=native={out}");
        println!("cargo:rustc-link-lib=static:+whole-archive=hushpen_vulkan_loader");
    }
}

// Keep Metal 4 and its deployment target confined to an optional executable.
// Command Line Tools alone still work via the runtime shader compiler.
fn build_nano() {
    use std::{fs, path::PathBuf, process::Command};
    let vendor = "../../vendor/cohere_metal";
    println!("cargo:rerun-if-changed={vendor}");
    println!("cargo:rerun-if-changed=nano");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    println!("cargo:rerun-if-env-changed=SDKROOT");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output"));
    let binary = out.ancestors().nth(3).unwrap().join("hushpen_nano");
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-version"])
        .output();
    if !sdk.is_ok_and(|s| {
        String::from_utf8_lossy(&s.stdout)
            .split('.')
            .next()
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|v| v >= 26)
    }) {
        staging::remove_stale_helper(&binary).expect("remove stale Nano helper");
        println!("cargo:warning=Nano uses the standard engine with SDKs before macOS 26");
        return;
    }
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "--sdk",
        "macosx",
        "swiftc",
        "-O",
        "-whole-module-optimization",
        "-swift-version",
        "5",
        "-target",
        "arm64-apple-macosx26.0",
        "-o",
    ])
    .arg(out.join("hushpen_nano"));
    cmd.args([
        "-Xlinker",
        "-sectcreate",
        "-Xlinker",
        "__TEXT",
        "-Xlinker",
        "__nano_graph",
        "-Xlinker",
        "nano/nano_graph.bin",
    ]);
    if std::env::var("PROFILE").as_deref() == Ok("debug") {
        cmd.args(["-D", "DEBUG"]);
    }
    let library = out.join("nano.metallib");
    let compiled = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "metal",
            "-std=metal4.0",
            "-ffast-math",
            "-mmacosx-version-min=26.0",
        ])
        .arg(PathBuf::from(vendor).join("Kernels.metal"))
        .arg(PathBuf::from(vendor).join("Alignment.metal"))
        .arg("-o")
        .arg(&library)
        .status()
        .is_ok_and(|s| s.success());
    if compiled {
        cmd.args([
            "-D",
            "NANO_METALLIB",
            "-Xlinker",
            "-sectcreate",
            "-Xlinker",
            "__TEXT",
            "-Xlinker",
            "__nano_metal",
            "-Xlinker",
        ])
        .arg(library);
    } else {
        println!("cargo:warning=Nano will compile shaders at runtime");
    }
    let mut resources = String::new();
    for entry in fs::read_dir(vendor)
        .unwrap()
        .chain(fs::read_dir("nano").unwrap())
    {
        let path = entry.unwrap().path();
        match path.extension().and_then(|s| s.to_str()) {
            Some("swift") => {
                cmd.arg(path);
            }
            Some("metal") if compiled => {}
            Some(ext @ ("json" | "metal")) => {
                let prefix = if ext == "json" { "nano_" } else { "" };
                let name = path.file_stem().unwrap().to_str().unwrap();
                let contents = fs::read_to_string(&path).unwrap();
                resources.push_str(&format!(
                    "let {prefix}{name} = ####\"\"\"\n{contents}\n\"\"\"####\n"
                ));
            }
            _ => {}
        }
    }
    let source = out.join("resources.swift");
    fs::write(&source, resources).unwrap();
    assert!(
        cmd.arg(source).status().expect("swiftc").success(),
        "Nano helper failed to build"
    );
    fs::copy(out.join("hushpen_nano"), binary).unwrap();
}
