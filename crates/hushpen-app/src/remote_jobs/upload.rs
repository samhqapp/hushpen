//! Split a finalized SessionWriter WAV below the shared server's 25 MiB multipart limit.
use std::io::{Read, Seek, SeekFrom};

pub(super) const PART: u64 = 24 * 1024 * 1024;
const HEADER: u64 = 44;
const SECOND: usize = 32_000;
const FRAME: usize = SECOND / 10;

pub(super) fn parts(
    wav: &mut (impl Read + Seek),
    bytes: u64,
    limit: u64,
    mut send: impl FnMut(&mut dyn Read, u64) -> Result<String, String>,
) -> Result<String, String> {
    let mut header = [0; HEADER as usize];
    let failed = |_| "could not read the recording.";
    wav.read_exact(&mut header).map_err(failed)?;
    if &header[..4] != b"RIFF" || &header[36..40] != b"data" || !bytes.is_multiple_of(2) {
        return Err("expected a session WAV.".into());
    }
    let mut result = String::new();
    let mut offset = HEADER;
    let mut tail = vec![0; 5 * SECOND];
    while offset < bytes {
        let left = bytes - offset;
        let count = if left <= limit {
            left
        } else {
            // Keep at least five seconds for the last part. Read only the seam into memory.
            let end = limit.min(left - tail.len() as u64);
            let start = end - tail.len() as u64;
            wav.seek(SeekFrom::Start(offset + start)).map_err(failed)?;
            wav.read_exact(&mut tail).map_err(failed)?;
            let (quiet, _) = tail
                .as_chunks::<FRAME>()
                .0
                .iter()
                .enumerate()
                .min_by_key(|(_, frame)| {
                    frame
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&s| u64::from(i16::from_le_bytes(s).unsigned_abs()))
                        .sum::<u64>()
                })
                .unwrap();
            start + (quiet * FRAME + FRAME / 2) as u64
        };
        header[4..8].copy_from_slice(&(count as u32 + 36).to_le_bytes());
        header[40..44].copy_from_slice(&(count as u32).to_le_bytes());
        wav.seek(SeekFrom::Start(offset)).map_err(failed)?;
        let mut body = header.as_slice().chain(wav.by_ref().take(count));
        let text = send(&mut body, HEADER + count)?;
        if !result.is_empty() && !text.trim().is_empty() {
            result.push(' ');
        }
        result.push_str(text.trim());
        offset += count;
    }
    Ok(result)
}

#[test]
fn shared_upload_keeps_each_sample_once_and_preserves_text_order() {
    use std::io::Cursor;
    let mut wav = vec![0; 44];
    wav[..4].copy_from_slice(b"RIFF");
    wav[36..40].copy_from_slice(b"data");
    wav.extend((0..SECOND * 30).map(|n| (n % 251) as u8));
    let mut received = Vec::new();
    let mut n = 0;
    let text = parts(
        &mut Cursor::new(&wav),
        wav.len() as u64,
        (15 * SECOND) as u64,
        |body, len| {
            let mut header = [0; 44];
            body.read_exact(&mut header).unwrap();
            assert_eq!(
                u32::from_le_bytes(header[40..44].try_into().unwrap()) as u64,
                len - HEADER
            );
            assert_eq!(
                body.read_to_end(&mut received).unwrap() as u64,
                len - HEADER
            );
            n += 1;
            Ok(n.to_string())
        },
    )
    .unwrap();
    assert_eq!(text, "1 2 3");
    assert_eq!(received, &wav[44..]);
}
