//! Timeline audio. Each media file's sound is decoded once into raw PCM in the
//! project's cache folder, so playback never has to seek inside a video file.
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const RATE: usize = 48_000;
/// Stereo 16-bit.
const FRAME: usize = 4;
const CHUNK_SECS: usize = 10;
const PEAKS_PER_SEC: usize = 100;

static DECODING: Mutex<()> = Mutex::new(());

/// The decoded audio of `media`, made on first use.
fn pcm(media: &Path) -> Result<PathBuf, String> {
    let name = media.file_name().ok_or("bad media name")?.to_string_lossy().into_owned();
    let dir = media.parent().and_then(Path::parent).ok_or("bad media path")?.join("cache");
    let out = dir.join(format!("{}.pcm", name));
    let _one_at_a_time = DECODING.lock().unwrap_or_else(|e| e.into_inner());
    let modified = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    if out.is_file() && modified(&out) >= modified(media) {
        return Ok(out);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{}.part", name));
    let args = ["-hide_banner", "-nostats", "-y", "-i"].map(crate::os);
    let tail = ["-vn", "-ac", "2", "-ar", "48000", "-f", "s16le"].map(crate::os);
    let mut all = args.to_vec();
    all.push(media.as_os_str());
    all.extend(tail);
    all.push(tmp.as_os_str());
    if let Err(e) = crate::run_tool_in("ffmpeg", &all, None) {
        // A video without a sound track is simply silent.
        if !e.contains("does not contain any stream") {
            return Err(e);
        }
        fs::write(&tmp, []).map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Ten seconds of sound starting at `index * 10` s; empty past the end.
fn read_chunk(pcm: &Path, index: u64) -> Result<Vec<u8>, String> {
    let len = (CHUNK_SECS * RATE * FRAME) as u64;
    let mut f = fs::File::open(pcm).map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(index.saturating_mul(len))).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    f.take(len).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

/// Loudest sample of each 10 ms, 0..1, for drawing the waveform.
fn read_peaks(pcm: &Path) -> Result<Vec<f32>, String> {
    let mut f = std::io::BufReader::new(fs::File::open(pcm).map_err(|e| e.to_string())?);
    let mut window = vec![0u8; RATE / PEAKS_PER_SEC * FRAME];
    let mut peaks = Vec::new();
    loop {
        let mut got = 0;
        while got < window.len() {
            match f.read(&mut window[got..]).map_err(|e| e.to_string())? {
                0 => break,
                n => got += n,
            }
        }
        if got == 0 {
            return Ok(peaks);
        }
        let loudest = window[..got].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs()).max().unwrap_or(0);
        peaks.push((loudest as f32 / 32768.0 * 1000.0).round() / 1000.0);
    }
}

#[tauri::command]
pub async fn audio_chunk(app: tauri::AppHandle, project: String, file: String, index: u64) -> Result<tauri::ipc::Response, String> {
    let media = crate::projects::media_file(&app, &project, &file)?;
    let bytes = crate::off_main(move || read_chunk(&pcm(&media)?, index)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub async fn audio_peaks(app: tauri::AppHandle, project: String, file: String) -> Result<Vec<f32>, String> {
    let media = crate::projects::media_file(&app, &project, &file)?;
    crate::off_main(move || read_peaks(&pcm(&media)?)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_and_peaks_cover_the_file() {
        let path = std::env::temp_dir().join(format!("litstudio-audio-test-{}.pcm", std::process::id()));
        // 10.5 s: silent except one full-scale sample 10.2 s in.
        let mut data = vec![0u8; RATE * FRAME * 21 / 2];
        let at = RATE * FRAME * 102 / 10;
        data[at..at + 2].copy_from_slice(&i16::MIN.to_le_bytes());
        fs::write(&path, &data).unwrap();
        assert_eq!(read_chunk(&path, 0).unwrap().len(), CHUNK_SECS * RATE * FRAME);
        assert_eq!(read_chunk(&path, 1).unwrap().len(), RATE * FRAME / 2);
        assert!(read_chunk(&path, 2).unwrap().is_empty());
        let p = read_peaks(&path).unwrap();
        assert_eq!(p.len(), 1050);
        assert_eq!((p[1019], p[1020]), (0.0, 1.0));
        let _ = fs::remove_file(&path);
    }
}
