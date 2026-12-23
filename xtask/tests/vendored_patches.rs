//! A newer copy of a vendored crate must keep the Hushpen patches that a person would miss.

use std::fs;
use std::path::Path;

/// Fails with `why` when `vendor/gpui-pre-windows/src/<file>` does not hold `text`.
#[track_caller]
fn windows_drawing_has(file: &str, text: &str, why: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../vendor/gpui-pre-windows/src")
        .join(file);
    let source = fs::read_to_string(&path).unwrap();
    assert!(source.contains(text), "{}: {why}", path.display());
}

/// Without `WS_POPUP` Windows gives the flow bar a caption and a border, which cut its ends off.
#[test]
fn a_windows_pop_up_opens_without_a_frame() {
    windows_drawing_has(
        "window.rs",
        "(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_POPUP)",
        "open WindowKind::PopUp with the style WS_POPUP",
    );
}

/// Accent state 2 paints a see-through layer over the whole rectangle around the flow bar.
#[test]
fn a_transparent_window_asks_windows_for_no_accent() {
    windows_drawing_has(
        "window.rs",
        "WindowBackgroundAppearance::Opaque | WindowBackgroundAppearance::Transparent => {
                set_window_composition_attribute(hwnd, None, 0);",
        "give a transparent window accent state 0",
    );
}

/// Added alphas make soft layers over each other too solid, with dark edges.
#[test]
fn soft_layers_of_a_transparent_window_blend() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../vendor/gpui-pre-windows/src/directx_renderer.rs");
    let source = fs::read_to_string(path).unwrap();
    assert!(
        !source.contains("DestBlendAlpha = D3D11_BLEND_ONE;"),
        "blend the alpha of the layer below with D3D11_BLEND_INV_SRC_ALPHA"
    );
}

/// Windows can list its software renderer before the real GPU.
#[test]
fn windows_draws_on_a_gpu_before_the_cpu() {
    windows_drawing_has(
        "directx_devices.rs",
        "adapters.sort_by_key(|(software, ..)| *software);",
        "try every GPU before the software renderer",
    );
}

/// Without it the UI thread redraws on every screen refresh, all day.
#[test]
fn the_windows_display_thread_sleeps_while_nothing_is_drawn() {
    windows_drawing_has(
        "vsync.rs",
        "pub(crate) static FRAME_DEMAND",
        "wait on FRAME_DEMAND between frames",
    );
}
