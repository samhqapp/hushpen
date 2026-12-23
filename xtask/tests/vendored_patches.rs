//! A newer copy of a vendored crate must keep the Hushpen patches that a person would miss.

use std::fs;
use std::path::Path;

fn vendored(path: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../vendor")
            .join(path),
    )
    .unwrap()
}

/// Without `WS_POPUP` Windows gives the flow bar a caption and a border, which cut its ends off.
#[test]
fn a_windows_pop_up_opens_without_a_frame() {
    let window = vendored("gpui-pre-windows/src/window.rs");
    assert!(
        window.contains("(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_POPUP)"),
        "vendor/gpui-pre-windows must open WindowKind::PopUp with the style WS_POPUP"
    );
}

/// Without it the UI thread redraws on every screen refresh, all day.
#[test]
fn the_windows_display_thread_sleeps_while_nothing_is_drawn() {
    let vsync = vendored("gpui-pre-windows/src/vsync.rs");
    assert!(
        vsync.contains("pub(crate) static FRAME_DEMAND"),
        "vendor/gpui-pre-windows must wait on FRAME_DEMAND between frames"
    );
}
