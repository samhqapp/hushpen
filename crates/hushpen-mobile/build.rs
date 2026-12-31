fn main() {
    // llama-cpp-2 keeps its context pointer private. Intercept its two lifetime
    // calls in the Android shared library so the pool lives as long as the context.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-arg-cdylib=-Wl,--wrap=llama_new_context_with_model");
        println!("cargo:rustc-link-arg-cdylib=-Wl,--wrap=llama_free");
    }
}
