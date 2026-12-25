//! Asks where to save a file. The test hook answers first when it has a path queued. Then the
//! platform dialog opens: the portal on Linux, the save panel on macOS. When the portal cannot
//! open on Linux, `rfd` tries the portal again and then zenity. On macOS and Windows the file is
//! saved in the folder the dialog would have opened.

use gpui_kit::AsyncApp;
#[cfg(any(test, not(target_os = "linux")))]
use std::path::Path;
use std::path::PathBuf;

/// `Ok(None)` is a cancelled dialog, which is not an error. `title` names the dialog where the
/// platform shows a title, such as "Export transcripts".
pub async fn choose(
    cx: &mut AsyncApp,
    title: &'static str,
    directory: PathBuf,
    name: String,
) -> Result<Option<PathBuf>, String> {
    #[cfg(feature = "test-automation")]
    if let Some(paths) = hushpen_testhook::dialogs::take_answer() {
        return Ok(paths.into_iter().next());
    }
    let asked = cx.update(|cx| cx.prompt_for_new_path(&directory, Some(&name)));
    match asked.await {
        Ok(Ok(chosen)) => Ok(chosen),
        Ok(Err(error)) => {
            log::warn!("the save dialog of the system did not open: {error}");
            fallback(cx, title, directory, name).await
        }
        Err(_) => Err("The save dialog was closed before it answered.".to_owned()),
    }
}

#[cfg(target_os = "linux")]
async fn fallback(
    cx: &mut AsyncApp,
    title: &'static str,
    directory: PathBuf,
    name: String,
) -> Result<Option<PathBuf>, String> {
    // The dialog blocks until the user answers, so it runs off the UI thread.
    Ok(cx
        .background_executor()
        .spawn(async move {
            rfd::FileDialog::new()
                .set_title(title)
                .set_directory(directory)
                .set_file_name(name)
                .save_file()
        })
        .await)
}

/// No second dialog here: the file goes to the folder the dialog would have opened, and the
/// notice after the save names it.
#[cfg(not(target_os = "linux"))]
async fn fallback(
    _cx: &mut AsyncApp,
    _title: &'static str,
    directory: PathBuf,
    name: String,
) -> Result<Option<PathBuf>, String> {
    Ok(Some(free_path(&directory, &name)))
}

/// `name` in `directory`, with a number when a file has that name: `Notes (2).txt`.
#[cfg(any(test, not(target_os = "linux")))]
fn free_path(directory: &Path, name: &str) -> PathBuf {
    let path = directory.join(name);
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, extension)) => (stem, format!(".{extension}")),
        None => (name, String::new()),
    };
    std::iter::once(path)
        .chain((2..).map(|number| directory.join(format!("{stem} ({number}){end}"))))
        .find(|path| !path.exists())
        .expect("the numbers do not end")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_without_a_dialog_never_replaces_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let name = "Read aloud.wav";
        for expected in ["Read aloud.wav", "Read aloud (2).wav", "Read aloud (3).wav"] {
            let path = free_path(folder.path(), name);
            assert_eq!(path, folder.path().join(expected));
            std::fs::write(path, "").unwrap();
        }
    }
}
