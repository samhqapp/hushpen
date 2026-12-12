//! A Dock click or `open -a Hushpen` on the running app sends a reopen event, and
//! `file_services` hands it to GPUI. GPUI runs the reopen callback only when told no window is
//! visible, and the flow bar panels are always visible. So the handler must always say no: with
//! the real count the hidden main window never came back, and it stayed out of the
//! accessibility tree. GPUI's method returns void, so the send must not read a BOOL back.

use std::fs;
use std::path::PathBuf;

#[test]
fn reopen_always_reaches_the_gpui_callback() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/file_services.rs");
    let text = fs::read_to_string(path).unwrap();
    let sends: Vec<&str> = text
        .lines()
        .filter(|line| line.contains(&["applicationShouldHandle", "Reopen:"].concat()))
        .collect();
    assert_eq!(
        sends.len(),
        1,
        "one reopen send in file_services.rs: {sends:?}"
    );
    let send = sends[0];
    assert!(
        send.contains("hasVisibleWindows: Bool::NO"),
        "pass Bool::NO, or GPUI drops the reopen while a flow bar is visible: {send}"
    );
    let line = text.lines().position(|line| line == send).unwrap();
    let before = text.lines().nth(line - 1).unwrap();
    assert!(
        before.contains("let _: () ="),
        "GPUI's reopen method returns void; read it as (): {before}"
    );
}
