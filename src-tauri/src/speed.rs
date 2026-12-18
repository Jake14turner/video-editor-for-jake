//! Sped-up footage. A player can't decode 10x of a 60 fps recording in real time, so the part a clip
//! uses is prepared once, already sped up, in the project's cache folder and then played at normal speed.
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

static ONE: Mutex<()> = Mutex::new(());
static CANCEL: AtomicBool = AtomicBool::new(false);
static PERCENT: AtomicU32 = AtomicU32::new(0);

/// A prepared file and the stretch of the source it covers, in seconds.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Proxy {
    path: String,
    from: f64,
    dur: f64,
    height: u32,
    fps: u32,
}

fn name(media: &str, from_ms: u64, dur_ms: u64, speed: u64, height: u32, fps: u32) -> String {
    format!("speed-{media}-{from_ms}-{dur_ms}-{speed}-{height}-{fps}.mp4")
}

/// (from_ms, dur_ms, speed, height, fps) of a prepared file for `media`.
fn parse(file: &str, media: &str) -> Option<(u64, u64, u64, u32, u32)> {
    let rest = file.strip_prefix("speed-")?.strip_prefix(media)?.strip_prefix('-')?.strip_suffix(".mp4")?;
    let p: Vec<&str> = rest.split('-').collect();
    if p.len() != 5 {
        return None;
    }
    Some((p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?, p[3].parse().ok()?, p[4].parse().ok()?))
}

fn covering(dir: &Path, media: &str, from_ms: u64, dur_ms: u64, speed: u64, height: u32, fps: u32) -> Option<Proxy> {
    for e in fs::read_dir(dir).ok()?.flatten() {
        let Some((f, d, s, h, r)) = parse(&e.file_name().to_string_lossy(), media) else { continue };
        if s == speed && h >= height && r >= fps && f <= from_ms && f + d >= from_ms + dur_ms {
            return Some(Proxy {
                path: e.path().to_string_lossy().into_owned(),
                from: f as f64 / 1000.0,
                dur: d as f64 / 1000.0,
                height: h,
                fps: r,
            });
        }
    }
    None
}

fn render(media: &Path, from: f64, dur: f64, speed: f64, height: u32, fps: u32) -> Result<Proxy, String> {
    let file = media.file_name().ok_or("bad media name")?.to_string_lossy().into_owned();
    let dir = media.parent().and_then(Path::parent).ok_or("bad media path")?.join("cache");
    let (from_ms, dur_ms) = ((from.max(0.0) * 1000.0).floor() as u64, (dur * 1000.0).ceil() as u64);
    let speed_m = (speed * 1000.0).round() as u64;
    let _one_at_a_time = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = covering(&dir, &file, from_ms, dur_ms, speed_m, height, fps) {
        return Ok(p);
    }
    CANCEL.store(false, Ordering::SeqCst);
    PERCENT.store(0, Ordering::SeqCst);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(name(&file, from_ms, dur_ms, speed_m, height, fps));
    let tmp = out.with_extension("part.mp4");
    let (from_s, dur_s) = (from_ms as f64 / 1000.0, dur_ms as f64 / 1000.0);
    let filter = format!("setpts=(PTS-STARTPTS)/{},fps={fps},scale=-2:'min({height},ih)'", speed_m as f64 / 1000.0);
    let mut cmd = crate::tool_command("ffmpeg")?;
    cmd.args(["-hide_banner", "-nostats", "-v", "error", "-progress", "pipe:1", "-y", "-hwaccel", "auto"]);
    cmd.args(["-ss", &from_s.to_string(), "-t", &dur_s.to_string(), "-i"]).arg(media);
    cmd.args(["-an", "-vf", &filter, "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-g", "15"]);
    cmd.args(["-pix_fmt", "yuv420p", "-movflags", "+faststart"]).arg(&tmp);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start ffmpeg: {e}"))?;
    let mut err = child.stderr.take().ok_or("no ffmpeg output")?;
    let errors = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let total_us = dur_s / speed * 1e6;
    for line in BufReader::new(child.stdout.take().ok_or("no ffmpeg output")?).lines().map_while(Result::ok) {
        if CANCEL.load(Ordering::SeqCst) {
            let _ = child.kill();
            break;
        }
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()) {
            PERCENT.store((us / total_us * 100.0).clamp(0.0, 99.0) as u32, Ordering::SeqCst);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    if CANCEL.load(Ordering::SeqCst) || !status.success() {
        let _ = fs::remove_file(&tmp);
        return Err(if CANCEL.load(Ordering::SeqCst) { "cancelled".into() } else { format!("ffmpeg failed: {}", errors.trim()) });
    }
    fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    covering(&dir, &file, from_ms, dur_ms, speed_m, height, fps).ok_or_else(|| "The prepared clip is missing.".into())
}

#[tauri::command]
pub async fn speed_render(app: tauri::AppHandle, project: String, file: String, from: f64, dur: f64, speed: f64, height: u32, fps: u32) -> Result<Proxy, String> {
    if !(speed > 1.0 && dur > 0.0) {
        return Err("Nothing to speed up.".into());
    }
    let media = crate::projects::media_file(&app, &project, &file)?;
    crate::off_main(move || render(&media, from, dur, speed, height.clamp(144, 2160), fps.clamp(1, 120))).await
}

#[tauri::command]
pub fn speed_progress() -> u32 {
    PERCENT.load(Ordering::SeqCst)
}

#[tauri::command]
pub fn speed_cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_files_are_reused_only_when_they_cover_the_request() {
        let dir = std::env::temp_dir().join(format!("litstudio-speed-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let media = "408-a, b-c.mp4";
        fs::write(dir.join(name(media, 1000, 5000, 10000, 720, 30)), []).unwrap();
        assert!(covering(&dir, media, 2000, 3000, 10000, 720, 30).is_some());
        assert!(covering(&dir, media, 500, 3000, 10000, 720, 30).is_none(), "starts earlier");
        assert!(covering(&dir, media, 2000, 9000, 10000, 720, 30).is_none(), "ends later");
        assert!(covering(&dir, media, 2000, 3000, 5000, 720, 30).is_none(), "other speed");
        assert!(covering(&dir, media, 2000, 3000, 10000, 1080, 30).is_none(), "needs more detail");
        assert!(covering(&dir, "408-a, b", 2000, 3000, 10000, 720, 30).is_none(), "other file");
        fs::remove_dir_all(&dir).unwrap();
    }
}
