//! Speech engine worker. It talks to the app over stdin and stdout only.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod buffers;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    hushpen_engine::engine_main(&args)
}
