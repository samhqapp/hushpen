//! On Linux with Vulkan, the worker opens libvulkan at run time (see vulkan_loader.c).

fn main() {
    println!("cargo:rerun-if-changed=vulkan_loader.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && std::env::var_os("CARGO_FEATURE_VULKAN").is_some()
    {
        // Whole archive: the symbol must win over -lvulkan, which --as-needed then drops.
        cc::Build::new()
            .file("vulkan_loader.c")
            .cargo_metadata(false)
            .compile("hushpen_vulkan_loader");
        let out = std::env::var("OUT_DIR").expect("OUT_DIR");
        println!("cargo:rustc-link-search=native={out}");
        println!("cargo:rustc-link-lib=static:+whole-archive=hushpen_vulkan_loader");
    }
}
