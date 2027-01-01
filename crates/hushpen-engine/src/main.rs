//! Speech engine worker. It talks to the app over stdin and stdout only.

fn main() -> std::process::ExitCode {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    hushpen_core::memory::prepare_speech_heap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    hushpen_engine::engine_main(&args)
}
