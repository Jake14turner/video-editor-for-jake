//! Projects on disk: Videos/Lit Studio/Projects/<name>/{project.json, media/}.
//! Videos rather than Documents so large media isn't picked up by OneDrive's
//! folder backup. Deleting a project moves it to Videos/Lit Studio/Deleted.

use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tauri::Manager;

pub(crate) fn base(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let videos = app.path().video_dir().map_err(|e| format!("Couldn't find your Videos folder: {}", e))?;
    Ok(videos.join("Lit Studio"))
}

fn projects_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let root = base(app)?.join("Projects");
    fs::create_dir_all(&root).map_err(|e| format!("Couldn't create {}: {}", root.display(), e))?;
    Ok(root)
}

/// A single, safe path component (project folder or media file name).
pub(crate) fn clean(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .take(100)
        .collect();
    let s = s.trim().trim_matches('.').trim().to_string();
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
    if reserved { format!("_{}", s) } else { s }
}

pub(crate) fn project_dir(app: &tauri::AppHandle, name: &str) -> Result<PathBuf, String> {
    let c = clean(name);
    if c.is_empty() || c != name {
        return Err(format!("\"{}\" isn't a usable project name.", name));
    }
    Ok(projects_root(app)?.join(c))
}

#[derive(Serialize)]
pub struct ProjectInfo {
    name: String,
    modified: u64,
    thumb: Option<String>,
    series: Option<String>,
}

#[tauri::command]
pub async fn project_list(app: tauri::AppHandle) -> Result<Vec<ProjectInfo>, String> {
    let root = projects_root(&app)?;
    super::off_main(move || {
        let mut out = Vec::new();
        for e in fs::read_dir(&root).map_err(|e| e.to_string())?.flatten() {
            if !e.path().is_dir() {
                continue;
            }
            let json = e.path().join("project.json");
            let meta = fs::metadata(&json).or_else(|_| fs::metadata(e.path()));
            let modified = meta
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let thumb = fs::read_to_string(&json)
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v| v.get("thumb").and_then(|t| t.as_str()).map(String::from));
            let series = fs::read_to_string(e.path().join("link.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v| v.get("series").and_then(|t| t.as_str()).map(String::from));
            out.push(ProjectInfo { name: e.file_name().to_string_lossy().to_string(), modified, thumb, series });
        }
        out.sort_by(|a, b| b.modified.cmp(&a.modified));
        Ok(out)
    })
    .await
}

/// Creates a new, empty project and returns the folder name actually used.
#[tauri::command]
pub fn project_create(app: tauri::AppHandle, name: String) -> Result<String, String> {
    let wanted = clean(&name);
    if wanted.is_empty() {
        return Err("Give the project a name.".into());
    }
    let root = projects_root(&app)?;
    let mut actual = wanted.clone();
    let mut n = 2;
    while root.join(&actual).exists() {
        actual = format!("{} {}", wanted, n);
        n += 1;
    }
    fs::create_dir_all(root.join(&actual).join("media")).map_err(|e| format!("Couldn't create the project: {}", e))?;
    Ok(actual)
}

#[derive(Serialize)]
pub struct OpenProject {
    dir: String,
    /// None for a project that has never been saved.
    data: Option<String>,
    /// File names present in media/, so missing ones can be reported.
    files: Vec<String>,
}

#[tauri::command]
pub fn project_open(app: tauri::AppHandle, name: String) -> Result<OpenProject, String> {
    let dir = project_dir(&app, &name)?;
    if !dir.is_dir() {
        return Err(format!("The project \"{}\" no longer exists.", name));
    }
    // Lets the webview stream this project's media (and nothing else new).
    app.asset_protocol_scope().allow_directory(&dir, true).map_err(|e| e.to_string())?;
    let file = dir.join("project.json");
    let data = if file.exists() {
        Some(fs::read_to_string(&file).map_err(|e| format!("Couldn't read {}: {}", file.display(), e))?)
    } else {
        None
    };
    let files = fs::read_dir(dir.join("media"))
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
        .unwrap_or_default();
    Ok(OpenProject { dir: dir.to_string_lossy().to_string(), data, files })
}

/// Writes project.json atomically, keeping the previous version as .bak.
#[tauri::command]
pub fn project_save(app: tauri::AppHandle, name: String, data: String) -> Result<(), String> {
    let dir = project_dir(&app, &name)?;
    if !dir.is_dir() {
        return Err("The project folder is gone.".into());
    }
    let file = dir.join("project.json");
    let tmp = dir.join("project.json.tmp");
    fs::write(&tmp, data).map_err(|e| format!("Couldn't save the project: {}", e))?;
    if file.exists() {
        let _ = fs::copy(&file, dir.join("project.json.bak"));
    }
    fs::rename(&tmp, &file).map_err(|e| format!("Couldn't save the project: {}", e))
}

#[tauri::command]
pub fn project_delete(app: tauri::AppHandle, name: String) -> Result<(), String> {
    let dir = project_dir(&app, &name)?;
    let bin = base(&app)?.join("Deleted");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    fs::rename(&dir, bin.join(format!("{} {}", name, super::now_ms())))
        .map_err(|e| format!("Couldn't delete the project: {}", e))
}

/// An existing file in a project's media folder.
pub fn media_file(app: &tauri::AppHandle, project: &str, file: &str) -> Result<PathBuf, String> {
    let c = clean(file);
    let path = project_dir(app, project)?.join("media").join(&c);
    if c != file || !path.is_file() {
        return Err(format!("{} isn't in the project's media folder.", file));
    }
    Ok(path)
}

/* ---------- media ---------- */

static COPYING: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

fn copying() -> std::sync::MutexGuard<'static, HashSet<PathBuf>> {
    COPYING.get_or_init(|| Mutex::new(HashSet::new())).lock().unwrap_or_else(|e| e.into_inner())
}

/// True while an imported file is still being copied into a project.
pub fn busy() -> bool {
    !copying().is_empty()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn header(req: &tauri::ipc::Request<'_>, key: &str) -> Result<String, String> {
    req.headers()
        .get(key)
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .ok_or_else(|| format!("Missing {}.", key))
}

/// One chunk of an imported file, as raw bytes. Chunks arrive in order; the
/// file only gets its real name once the last one is in.
#[tauri::command]
pub fn project_media_write(app: tauri::AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let dir = project_dir(&app, &header(&request, "x-project")?)?.join("media");
    let file = clean(&header(&request, "x-file")?);
    if file.is_empty() {
        return Err("Bad media file name.".into());
    }
    let first = header(&request, "x-first")? == "1";
    let last = header(&request, "x-last")? == "1";
    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(b) => b.as_slice(),
        _ => return Err("Expected raw bytes.".into()),
    };
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(&file);
    let part = dir.join(format!("{}.part", file));
    copying().insert(part.clone());
    let written = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(first)
        .append(!first)
        .open(&part)
        .and_then(|mut f| f.write_all(bytes))
        .and_then(|_| if last { fs::rename(&part, &target) } else { Ok(()) });
    if last || written.is_err() {
        copying().remove(&part);
    }
    written.map_err(|e| format!("Couldn't copy {} into the project: {}", file, e))
}

/// Copies a generated animation from the app's render folder into the project.
#[tauri::command]
pub async fn project_copy_render(app: tauri::AppHandle, name: String, src: String, file: String) -> Result<(), String> {
    let dir = project_dir(&app, &name)?.join("media");
    let renders = super::renders_root(&app);
    super::off_main(move || {
        let renders = fs::canonicalize(&renders).map_err(|e| e.to_string())?;
        let src = fs::canonicalize(&src).map_err(|e| format!("{}: {}", src, e))?;
        if !src.starts_with(&renders) {
            return Err("That file isn't a Lit Studio render.".into());
        }
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        fs::copy(&src, dir.join(clean(&file))).map(|_| ()).map_err(|e| e.to_string())
    })
    .await
}

/* ---------- choices that outlive a restart ---------- */

/// Chosen folders and the like, in Videos/Lit Studio/settings.json. The
/// webview's own storage is tied to the address the page is served from, which
/// can change between launches, so it can't be relied on.
#[tauri::command]
pub fn prefs_load(app: tauri::AppHandle) -> Result<std::collections::BTreeMap<String, String>, String> {
    let file = base(&app)?.join("settings.json");
    Ok(fs::read_to_string(file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}

#[tauri::command]
pub fn prefs_set(app: tauri::AppHandle, key: String, value: String) -> Result<(), String> {
    let mut all = prefs_load(app.clone())?;
    all.insert(key, value);
    let dir = base(&app)?;
    let part = dir.join("settings.json.part");
    fs::create_dir_all(&dir)
        .and_then(|_| fs::write(&part, serde_json::to_string(&all).unwrap_or_default()))
        .and_then(|_| fs::rename(&part, dir.join("settings.json")))
        .map_err(|e| format!("Couldn't save your settings: {}", e))
}

/* ---------- assets for hand-placed animations ---------- */

#[derive(Serialize)]
pub struct Asset {
    name: String,
    path: String,
}

/// Lets the user pick files for an animation and copies them into the project.
#[tauri::command]
pub async fn project_pick_assets(app: tauri::AppHandle, name: String) -> Result<Vec<Asset>, String> {
    let dir = project_dir(&app, &name)?.join("assets");
    super::off_main(move || {
        let Some(files) = rfd::FileDialog::new().set_title("Assets for this animation").pick_files() else {
            return Ok(Vec::new());
        };
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        files
            .into_iter()
            .map(|src| {
                let original = clean(&src.file_name().unwrap_or_default().to_string_lossy());
                let mut file = original.clone();
                let mut n = 2;
                while dir.join(&file).exists() {
                    file = format!("{}-{}", n, original);
                    n += 1;
                }
                fs::copy(&src, dir.join(&file)).map_err(|e| format!("Couldn't copy {}: {}", original, e))?;
                Ok(Asset { name: original, path: dir.join(&file).to_string_lossy().to_string() })
            })
            .collect()
    })
    .await
}

/* ---------- export ---------- */

#[tauri::command]
pub fn export_pick_path(app: tauri::AppHandle, name: String) -> Option<String> {
    let mut dialog = rfd::FileDialog::new()
        .add_filter("MP4 video", &["mp4"])
        .set_file_name(format!("{}.mp4", clean(&name)));
    if let Ok(v) = app.path().video_dir() {
        dialog = dialog.set_directory(v);
    }
    dialog.save_file().map(|p| {
        let p = if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4")) { p } else { p.with_extension("mp4") };
        p.to_string_lossy().to_string()
    })
}

#[tauri::command]
pub fn reveal_file(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.is_file() {
        return Err("That file isn't there any more.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", p.display()))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_single_safe_components() {
        assert_eq!(clean("Rotten flesh?"), "Rotten flesh");
        assert!(!clean("../a/b").contains(['/', '\\']));
        assert_eq!(clean(".."), "");
        assert_eq!(clean("CON"), "_CON");
        assert_eq!(clean("3-video (final).mp4"), "3-video (final).mp4");
        assert_eq!(percent_decode("My%20clip%20%C3%A9"), "My clip é");
    }
}
