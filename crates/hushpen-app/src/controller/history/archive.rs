use hushpen_audio::{decode::FileDecoder, session::SessionWriter};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

type Error = Box<dyn std::error::Error + Send + Sync>;

fn decode(path: &Path, mut output: Option<SessionWriter>) -> Result<u64, Error> {
    let mut decoder = FileDecoder::open(path)?;
    let mut pcm = Vec::new();
    let mut samples = 0;
    loop {
        pcm.clear();
        let more = decoder.read(&mut pcm)?;
        samples += pcm.len() as u64;
        if let Some(writer) = &mut output {
            writer.write(&pcm)?;
        }
        if !more {
            break;
        }
    }
    if let Some(writer) = output {
        writer.finalize()?;
    }
    Ok(samples)
}

/// Keep the temporary WAV alive just for the reprocess job, including remote uploads.
pub(super) fn prepare(path: &mut PathBuf) -> Result<Option<TempDir>, Error> {
    if path.extension().is_none_or(|ext| ext != "m4a") {
        return Ok(None);
    }
    let dir = tempfile::tempdir_in(path.parent().ok_or("no audio directory")?)?;
    let wav = dir.path().join("retry.wav");
    decode(path, Some(SessionWriter::create(&wav)?))?;
    *path = wav;
    Ok(Some(dir))
}

#[cfg(target_os = "macos")]
fn encode(wav: &Path) -> Result<TempDir, Error> {
    let dir = tempfile::tempdir_in(wav.parent().ok_or("no audio directory")?)?;
    let output = dir.path().join("compact.m4a");
    let size = wav.metadata()?.len();
    let status = std::process::Command::new("/usr/bin/afconvert")
        .args(["-f", "m4af", "-d", "aac", "-b", "48000"])
        .arg(wav)
        .arg(&output)
        .status()?;
    if !status.success() || output.metadata()?.len() >= size {
        return Err("no smaller archive".into());
    }
    // Session files are mono signed 16-bit. AAC can add a little encoder padding.
    if decode(&output, None)?.abs_diff(size / 2) > 4096 {
        return Err("archive duration mismatch".into());
    }
    std::fs::File::open(&output)?.sync_all()?;
    Ok(dir)
}

#[cfg(target_os = "macos")]
impl super::Controller {
    pub(super) fn compact_recording(
        &self,
        session: u64,
        id: String,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let wav = self.storage.data.audio_dir().join(format!("{id}.wav"));
        let input = wav.clone();
        let job = cx
            .background_executor()
            .spawn(async move { encode(&input) });
        cx.spawn(async move |this, cx| {
            let dir = match job.await {
                Ok(dir) => dir,
                Err(err) => {
                    log::warn!("Keeping original recording after compression failed: {err}");
                    return;
                }
            };
            let _ = this.update(cx, |me, cx| {
                if !wav.is_file()
                    || me
                        .reprocess
                        .as_ref()
                        .is_some_and(|(active, _)| active == &id)
                {
                    return;
                }
                let compact = wav.with_extension("m4a");
                if let Err(err) = std::fs::hard_link(dir.path().join("compact.m4a"), &compact) {
                    log::warn!("Could not install compact recording: {err}");
                    return;
                }
                if !matches!(
                    hushpen_store::history::compact_audio(&me.storage.database, &id),
                    Ok(true)
                ) {
                    let _ = std::fs::remove_file(&compact);
                    return;
                }
                if let Some(run) = me.runs.get_mut(&session)
                    && run.wav.as_ref() == Some(&wav)
                {
                    run.wav = Some(compact);
                }
                if let Err(err) = std::fs::remove_file(&wav) {
                    log::warn!("Could not remove original recording after compression: {err}");
                }
                me.history_changed(cx);
            });
        })
        .detach();
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn compact_history_audio_round_trips_for_playback_and_retry() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("sample.wav");
    let mut writer = SessionWriter::create(&wav).unwrap();
    let pcm: Vec<_> = (0..16000).map(|n| (n as f32 * 0.1).sin() * 0.2).collect();
    for _ in 0..5 {
        writer.write(&pcm).unwrap();
    }
    writer.finalize().unwrap();
    let archive = encode(&wav).unwrap();
    let mut path = archive.path().join("compact.m4a");
    let player = hushpen_audio::Player::open(&path).unwrap();
    assert!(player.duration_ms().abs_diff(5000) < 260);
    let guard = prepare(&mut path).unwrap();
    assert!(hushpen_audio::session::SessionReader::open(&path).is_ok());
    drop(guard);
    assert!(!path.exists());
    assert!(wav.exists());
}
