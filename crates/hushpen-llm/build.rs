//! On Linux and Windows with Vulkan, the worker opens the Vulkan loader at run time (see the engine's
//! vulkan_loader.c).

fn main() {
    println!("cargo:rerun-if-changed=../hushpen-engine/vulkan_loader.c");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if matches!(target.as_str(), "linux" | "windows")
        && std::env::var_os("CARGO_FEATURE_VULKAN").is_some()
    {
        cc::Build::new()
            .file("../hushpen-engine/vulkan_loader.c")
            .cargo_metadata(false)
            .compile("hushpen_vulkan_loader");
        let out = std::env::var("OUT_DIR").expect("OUT_DIR");
        println!("cargo:rustc-link-search=native={out}");
        println!("cargo:rustc-link-lib=static:+whole-archive=hushpen_vulkan_loader");
    }
}
