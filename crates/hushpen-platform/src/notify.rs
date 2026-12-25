//! A system notification: the freedesktop service on Linux, Notification Center on macOS, and
//! a toast on Windows. The words go to the system as data, never as part of a script.

use std::io;

#[cfg(target_os = "linux")]
pub fn show(title: &str, body: &str) -> io::Result<()> {
    use std::collections::HashMap;
    use zbus::zvariant::Value;

    // The service may read the body as markup.
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let hints: HashMap<&str, Value> = HashMap::new();
    zbus::blocking::Connection::session()
        .and_then(|bus| {
            bus.call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(
                    "Hushpen",
                    0u32,
                    "",
                    title,
                    body.as_str(),
                    Vec::<&str>::new(),
                    hints,
                    // The service's own time on screen.
                    -1i32,
                ),
            )
        })
        .map(drop)
        .map_err(io::Error::other)
}

// shortcut: macOS shows this under Script Editor's name and icon; use UNUserNotificationCenter
// when the signed app asks for the notification permission.
#[cfg(target_os = "macos")]
pub fn show(title: &str, body: &str) -> io::Result<()> {
    let mut command = std::process::Command::new("/usr/bin/osascript");
    command.args([
        "-e",
        "on run argv",
        "-e",
        "display notification (item 2 of argv) with title (item 1 of argv)",
        "-e",
        "end run",
        "--",
        title,
        body,
    ]);
    finished(command)
}

#[cfg(target_os = "windows")]
pub fn show(title: &str, body: &str) -> io::Result<()> {
    use std::os::windows::process::CommandExt as _;
    const NO_WINDOW: u32 = 0x0800_0000;
    // PowerShell's own app id, so the toast needs no shortcut of ours in the Start menu.
    const SCRIPT: &str = "\
$m=[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime];\
$x=$m::GetTemplateContent(1);\
$t=$x.GetElementsByTagName('text');\
$null=$t.Item(0).AppendChild($x.CreateTextNode($env:HUSHPEN_TITLE));\
$null=$t.Item(1).AppendChild($x.CreateTextNode($env:HUSHPEN_BODY));\
$n=[Windows.UI.Notifications.ToastNotification,Windows.UI.Notifications,ContentType=WindowsRuntime]::new($x);\
$m::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe').Show($n)";
    let mut command = std::process::Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("HUSHPEN_TITLE", title)
        .env("HUSHPEN_BODY", body)
        .creation_flags(NO_WINDOW);
    finished(command)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn finished(mut command: std::process::Command) -> io::Result<()> {
    let status = command.status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other(format!("the notification command ended with {status}")))
}
